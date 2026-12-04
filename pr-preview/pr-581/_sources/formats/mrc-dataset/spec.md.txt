# MRC as a dataset

The dataset layout ([§9](#9-dataset-layouts))
of an MRC2014 file: the group `dataset` that the MRC convention's
hierarchy ([mrc.md](../mrc/spec.md)) also holds, which xarray opens as a dataset
with named dimensions and coordinates in angstroms. It is written by the
MRC profile ([mrc.md §8](../mrc/spec.md#8-mrc-profile)) beside the image layout,
from the same read of the file, and references the same bytes. The rules it shares with refkv's other conventions are stated
for it in [Part 2](#part-2-the-conventions-general-rules); "the MRC convention §n" is a section of
[mrc.md](../mrc/spec.md).

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `f139bf4e-7bab-4c3c-9b2d-66ba747f9b93` ·
Schema: [schema.json](schema.json)

Changes: [changes/mrc-dataset/](changes/), one file per change.

Changes before 2026-10-22 are recorded in
[the revision log of VIRTUALIZE.md](https://github.com/d-v-b/refkv/blob/history/zarrify-revisions/spec/history/virtualize/REVISIONS.md), this document's earlier
name, up to
[revision 29](https://github.com/d-v-b/refkv/blob/history/zarrify-revisions/spec/history/virtualize/REVISIONS.md#revision-29-no-recorded-revision-the-profile-registry).

This document has two parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)):
it is a convention alone, and its general rules are its Part 2.

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§8](#8-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is on the source metadata node ([§6](#6-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

## Layout

The dataset's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)), under the
hierarchy's root, which [the MRC convention's layout](../mrc/spec.md#layout) gives:

| prefix | type | structure | description |
|---|---|---|---|
| `dataset/zarr.json` | group | [`DatasetGroup`](#type-datasetgroup) | the dataset ([§1](#1-declaration)) |
| `dataset/zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `dataset/zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"mrc-dataset"`, `version` the convention's version, `source.url` the file's URL, no `layouts` ([§1](#1-declaration)) |
| `dataset/zarr.json#/attributes/refkv_zarrified/mrc-dataset` | attribute | [`MrcRoot`](../mrc/spec.md#type-mrcroot) | the group's source metadata ([§4](#4-source-metadata)) |
| `dataset/data/zarr.json` | array | [`MrcDataVariable`](#type-mrcdatavariable) | the data variable ([§2](#2-the-data-variable)) |
| `dataset/data/c/<coords>` | chunk | [`MrcChunk`](../mrc/spec.md#type-mrcchunk) | every chunk of the data variable: the same reference, or the same copied bytes, as the image layout's chunk `0/c/<coords>` ([§2](#2-the-data-variable)) |
| `dataset/<a>/zarr.json` | array | [`MrcCoordinateVariable`](#type-mrccoordinatevariable) | the coordinate variable of the dimension `<a>`, when the data variable has that dimension and the file has a voxel size along it ([§3](#3-coordinates)) |
| `dataset/<a>/c/<q>` | chunk | [`MrcCoordinateChunk`](#type-mrccoordinatechunk) | every chunk of a coordinate variable ([§3](#3-coordinates)) |

| placeholder | value |
|---|---|
| `<coords>` | the chunk's coordinates along the data variable's dimensions, in decimal, one key segment each: as the image layout's ([the MRC convention's layout](../mrc/spec.md#layout)), two to four segments |
| `<a>` | `x`, `y` or `z` |
| `<q>` | the chunk's index along the coordinate variable, in decimal |

## 1. Declaration

The group `dataset`, a child of the root, declares the convention by
[§6](#6-attributes) and [§9](#9-dataset-layouts),
with `"profile": "mrc-dataset"`, `"version": 0`, the
file's URL as `source.url`, and the source metadata of [§4](#4-source-metadata)
as the member `"mrc-dataset"`. Its CMO is:

```json
{
  "uuid": "f139bf4e-7bab-4c3c-9b2d-66ba747f9b93",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/mrc-dataset/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/mrc-dataset/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a MRC dataset source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"f139bf4e-7bab-4c3c-9b2d-66ba747f9b93"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/mrc-dataset/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-mrc-dataset-v<N>/formats/mrc-dataset/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/mrc-dataset/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-mrc-dataset-v<N>/formats/mrc-dataset/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a MRC dataset source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

There are no other members. The convention's version is in the URLs, and changes as
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**, says.

The root of the hierarchy, which declares the MRC convention, names this
group as `"layouts": {"dataset": "dataset"}` ([§6](#6-attributes)).
The group's arrays have no attributes but those of [§2](#2-the-data-variable)
and [§3](#3-coordinates).

## 2. The data variable

`dataset/data` holds the file's values: the array of
[the MRC convention §4.1](../mrc/spec.md#41-the-array), with the same shape, data
type, chunk grid, codecs and fill value, and the same chunks, each the
same reference as the image layout's chunk at the same coords, or the same
copied bytes ([the MRC convention §8.2](../mrc/spec.md#82-chunks)). Its
dimensions are, by the kind of file, with `S`, `R` and `C` the names the
axis map gives the sections, the rows and the columns
([the MRC convention §4.1](../mrc/spec.md#41-the-array): `z`, `y`, `x` for the
standard map):

| kind | `dimension_names` |
|---|---|
| image | `[R, C]` |
| image stack | `["section", R, C]` |
| volume | `[S, R, C]` |
| volume stack | `["volume", S, R, C]` |

The sections of an image stack are independent images and the volumes of a
volume stack independent volumes, so their index dimensions say so rather
than borrowing a spatial or temporal name.

<a id="type-mrcdatavariable"></a>**`MrcDataVariable`**, `dataset/data/zarr.json`: a
[`DataVariable`](#type-datavariable), the image layout's
[`MrcArray`](../mrc/spec.md#type-mrcarray) but for these members:

| member | type | presence | value |
|---|---|---|---|
| `dimension_names` | array of string | required | by the kind of file, from the table above |
| `attributes` | [`MrcDataAttributes`](#type-mrcdataattributes) | required | the CF attributes |

<a id="type-mrcdataattributes"></a>**`MrcDataAttributes`**, `{"actual_range": [dmin, dmax]}`
or `{}`:

| member | type | presence | value |
|---|---|---|---|
| `actual_range` | array of number | optional | `[dmin, dmax]`, present when the data type is not `complex64`, and `dmin` and `dmax` are finite with `dmax > dmin` (the case in which the image layout has a display window, [the MRC convention §4.3](../mrc/spec.md#43-channels)); absent otherwise |

## 3. Coordinates

Each of the dimensions `x`, `y` and `z` that the data variable has, and
along which the file has a **voxel size** `s`
([the MRC convention §4.2](../mrc/spec.md#42-scales-units-and-position)), has the
coordinate variable `dataset/<a>`, of the dimension's length `n`, whose
position at index `i` is `o + i × s`, where `o` is the first value's position `p` along that
axis when the image layout has a translation
([the MRC convention §4.2](../mrc/spec.md#42-scales-units-and-position): a volume
or a volume stack whose `origin` is finite and not all 0), and 0
otherwise. These are regular steps, stored as the index
([§9](#9-dataset-layouts)): a `uint32` array of
`0 … n − 1`. A CF-decoding reader sees `i × s + o` in binary64. A dimension
without a voxel size, and the index dimensions `section` and `volume`, have no coordinate
variable.

<a id="type-mrccoordinatevariable"></a>**`MrcCoordinateVariable`**, `dataset/<a>/zarr.json`: a
[`CoordinateVariable`](#type-coordinatevariable) of regular steps (the index),
named as its dimension `<a>`, with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[n]` |
| `data_type` | string | required | `"uint32"` |
| `chunk_grid` | object | required | regular, the chunk shape `[min(n, 2^17)]` |
| `codecs` | array of object | required | `numcodecs.delta` (`<u4`), `bytes` (little-endian) and `gzip` (level 6): `[{"name": "numcodecs.delta", "configuration": {"dtype": "<u4"}}, {"name": "bytes", "configuration": {"endian": "little"}}, {"name": "gzip", "configuration": {"level": 6}}]` |
| `dimension_names` | array of string | required | `["<a>"]`, the dimension's name |
| `attributes` | [`MrcCoordinateAttributes`](#type-mrccoordinateattributes) | required | the CF attributes |

<a id="type-mrccoordinateattributes"></a>**`MrcCoordinateAttributes`**, in this order:

| member | type | presence | value |
|---|---|---|---|
| `units` | string | required | `"angstrom"` |
| `scale_factor` | number | required | `s`, the voxel size along the dimension |
| `add_offset` | number | required | `o`, the first value's position along the dimension, or 0 (above) |

<a id="type-mrccoordinatechunk"></a>**`MrcCoordinateChunk`**, the chunk `q` of a coordinate
variable, a bytes entry:

| part | range | presence | value |
|---|---|---|---|
| the indexes | `bytes` | required | each chunk's bytes as [§9](#9-dataset-layouts) gives them: the chunk's indexes, delta-coded, as little-endian `uint32`, in one gzip member |

## 4. Source metadata

The group's source metadata `"mrc-dataset"` is the object of
[the MRC convention §5.1](../mrc/spec.md#51-the-root), an [`MrcRoot`](../mrc/spec.md#type-mrcroot), member for member
(`byte_order`, `kind`, `data_type`, `header`, `axis_map`, `voxel_size`),
so that the group describes its source by itself. The file's bytes are referenced at the root's
`refkv_source/file` ([§8](#8-the-sources-bytes)); the group has no
reference of its own.

## 5. Example

The volume of [the MRC convention §6](../mrc/spec.md#6-example) (the fixture
`formats/mrc/fixtures/mrc_volume_float32_le.mrc`, `4 × 3 × 2` float32 voxels of
1.5 angstroms, origin `(-1.5, 2, 7.25)`) has, beside its image layout, the
group `dataset` with the arrays `data` (`[2, 3, 4]`, dimensions `z`, `y`,
`x`, the chunk `dataset/data/c/0/0/0` the range `(1024, 96)` of source 0,
as `0/c/0/0/0` is), `z` (`[7.25, 8.75]`), `y` (`[2, 3.5, 5]`) and `x` (`[-1.5, 0, 1.5, 3]`), each stored as the index `0 … n − 1` with `scale_factor` 1.5 and its
`add_offset`, with `{"units": "angstrom"}`, and in xarray:

```
<xarray.Dataset>
Dimensions:  (z: 2, y: 3, x: 4)
Coordinates:
  * z        (z) float64 7.25 8.75
  * y        (y) float64 2.0 3.5 5.0
  * x        (x) float64 -1.5 0.0 1.5 3.0
Data variables:
    data     (z, y, x) float32 ...
```

An image stack of 20 sections (the fixture `mrc_chunk_sections.mrc`, whose `cella` along z is
1, its one section's) has `data` with the dimensions `section`, `y`, `x`, coordinates `y` and
`x`, and no coordinate for `section`, a stack's index ([§9](#9-dataset-layouts)).

# Part 2. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after its own rules so that those come first.

## 6. Attributes

**Which nodes.** The group `dataset` declares the convention, as a root declares its format's
([§9](#9-dataset-layouts)). In an output a plugin wrote ([spec/layout.md](../../spec/layout.md)), a
declaration a node of it holds, one kept from the base among them, is the plugin's claim, which
refkv neither checks nor vouches for. No other node of the dataset declares it: its variables have
no source metadata. The root of the hierarchy declares the MRC convention, and names the group in
its `layouts` ([mrc.md §9](../mrc/spec.md#9-attributes)). The group has, in its attributes, the members of
a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) | required | the property (below) |

**The property.** The group's `refkv_zarrified` is the object

```json
{"profile": "mrc-dataset", "version": N, "source": {"url": "<U>"}, "mrc-dataset": S}
```

`N` is the convention's version, and `S` is the group's **source metadata**, which
[§4](#4-source-metadata) specifies.

<a id="type-rootproperty"></a>**`RootProperty`**, the group's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"mrc-dataset"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"mrc-dataset"` | [`MrcRoot`](../mrc/spec.md#type-mrcroot) | required | `S`, the group's source metadata ([§4](#4-source-metadata)) |

It has no `layouts`.

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the file |

There are no other members. The property holds no time and nothing about the program that made
the hierarchy, so that two conforming producers make equivalent hierarchies from the same source. A
separate convention records the program, on the hierarchy's root only:
[spec/provenance.md](../../spec/provenance.md), whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else; that layout is what a producer of the format
writes. A reader ignores the members it does not know, and the convention's JSON Schema accepts them
without checking them.

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where the convention places them:

| member | defined by | on |
|---|---|---|
| the CF attributes | [§9](#9-dataset-layouts) | the variables |
| `zarr_conventions` | [`Declaration`](#type-declaration) | the group `dataset` |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 7. Arrays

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

with no other members, and the values [§2](#2-the-data-variable) and [§3](#3-coordinates) give.
Chunk keys are `<array path>/c/<i0>/<i1>/...`. A chunk whose data the file does not contain has no
entry (it reads as the fill value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string or object | required | a Zarr v3 data type: the data variable's of [the MRC convention §3](../mrc/spec.md#3-data-types), a coordinate variable's `"uint32"` |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number, array of number or object | required | `0`, or the data variable's of [the MRC convention §4.1](../mrc/spec.md#41-the-array) |
| `codecs` | array of object | required | the data variable's of [the MRC convention §4.1](../mrc/spec.md#41-the-array), or a coordinate variable's ([§9](#9-dataset-layouts)) |
| `dimension_names` | array of string | required | the dimensions' names, in order |
| `attributes` | object | required | the CF attributes ([§9](#9-dataset-layouts)), or `{}` |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json`, the group `dataset`'s:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | a [`DatasetGroup`](#type-datasetgroup) |

[`MrcDataVariable`](#type-mrcdatavariable) and
[`MrcCoordinateVariable`](#type-mrccoordinatevariable) name the arrays' types after this one, by the
members they give; the members they do not name are as here.

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own (and its names for numcodecs' codecs), the zarr-extensions registry's, or
refkv's own, which are named `refkv.<codec>`:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `gzip` | zarr-python | zarr-python |  |
| `numcodecs.delta` | zarr-python | zarr-python |  |
| `packbits` | zarr-extensions | refkv |  |
| `refkv.skip` | refkv | refkv | [npy.md §4.4](../npy/spec.md#44-the-refkvskip-codec) |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says (no codec of the others drops the header and extended header that a gzipped MRC file's stream
inflates to, [mrc.md §8.4](../mrc/spec.md#84-gzipped-files)). refkv's Python package provides its own codecs
to zarr-python through the `zarr.codecs` entry points.

## 8. The source's bytes

The hierarchy references the file's bytes whole, at the root's `refkv_source/file`, a reference
whose single range is `(0, 0, Z)`, `Z` the file's size, and records nothing of how a producer read
them ([mrc.md §15](../mrc/spec.md#15-the-sources-bytes)). A reader that wants a value the hierarchy does not
present reads it from those bytes, by the MRC2014 standard. The group `dataset` has no reference of
its own, and no `refkv_source`: a copied-out group no longer has the file's bytes
([§9](#9-dataset-layouts)). Its nodes are under `dataset`, so none is at `refkv_source` or below it.

## 9. Dataset layouts

The image layout of [mrc.md](../mrc/spec.md) serves viewers; the file is also presented, in the same
hierarchy, as a **dataset**: a group that xarray and other labeled-array readers open as a
dataset, whose arrays are its data variables and coordinate variables, with dimensions named by
`dimension_names` and coordinates that give each index a position. The two layouts reference the
same bytes of the source; neither copies the other's chunks. This convention, `mrc-dataset`, with
its own UUID, schema and document, specifies the layout's variables and where each comes from.

**The node.** The dataset is the child group `dataset` of the root. The root names it in
`layouts` ([mrc.md §9](../mrc/spec.md#9-attributes)). The group declares this convention as a root
declares its format's ([§6](#6-attributes)): its `refkv_zarrified` has `profile`
(`mrc-dataset`), `version`, `source` and the source metadata member `"mrc-dataset"`, so that the
group describes itself when it is copied out of the hierarchy. OME-NGFF readers ignore it, as they
do `refkv_source`. The group has no source metadata node of its own: the references to the
source's bytes ([§8](#8-the-sources-bytes)) are the root's `refkv_source`, which a copied-out group
no longer has.

**Variables.** Every array of the group is as in [§7](#7-arrays), with `dimension_names`, and is a
data variable or a coordinate variable:

- The **data variable** holds the source's values. Its shape, data type, chunk grid and codecs are
  those of the image layout's array for the same values, its dimensions are named as
  [§2](#2-the-data-variable) says (a stack's index dimension by what it indexes, `section` or
  `volume`, not by an image axis type), and its chunks are the same references as that array's
  chunks, range for range (an edge chunk's copy is copied again). Its attributes hold, when the
  convention gives it, the CF attribute `actual_range` (`[min, max]`, two numbers).
- A **coordinate variable** gives the positions along one dimension: a 1-D array named as the
  dimension, of that dimension's length `n`, with the attribute `units`, a UDUNITS symbol or name
  (`angstrom`), and the chunk shape `[min(n, 2^17)]`. Its values are derived from the source's
  header (the source holds no such bytes), so its chunks are bytes entries. Its positions are
  **regular steps** `o + i × s`, stored as the **index**: a `uint32` array of the values
  `0 … n − 1` with the CF attributes `scale_factor` (`s`) and `add_offset` (`o`), both binary64,
  which a CF-decoding reader (xarray) turns into `i × s + o` in binary64 (the product first), and
  the codecs `[{"name": "numcodecs.delta", "configuration": {"dtype": "<u4"}}, {"name": "bytes",
  "configuration": {"endian": "little"}}, {"name": "gzip", "configuration": {"level": 6}}]`. A
  chunk's bytes are its indexes delta-coded (the first as it is, each other less the one before:
  `q × c, 1, 1, …`, the ramp going on past `n` into the last chunk's padding), as little-endian
  `uint32`, then one gzip member (RFC 1952, no name, time or extra field) of a deflate stream at
  level 6. A ramp of a million positions is then a few kilobytes.

  A dimension without a coordinate variable is allowed, and is how the convention leaves out a
  position it cannot give (an axis with no valid voxel size, a stack's index).

Variables have no other attributes, and the group's attributes are `zarr_conventions` and
`refkv_zarrified` alone.

<a id="type-datasetgroup"></a>**`DatasetGroup`**, the dataset's attributes: a
[`Declaration`](#type-declaration) whose `refkv_zarrified` is a [`RootProperty`](#type-rootproperty)
of the profile `mrc-dataset`, with no `layouts`, and the source metadata member `"mrc-dataset"`
([§4](#4-source-metadata)).

<a id="type-datavariable"></a>**`DataVariable`**: the [`ArrayDocument`](#type-arraydocument) of the
image layout's array for the same values, but for:

| member | type | presence | value |
|---|---|---|---|
| `dimension_names` | array of string | required | as [§2](#2-the-data-variable) names them |
| `attributes` | object | required | the CF attribute the convention gives: `actual_range` (`[min, max]`, two numbers), optional; else `{}` |

<a id="type-coordinatevariable"></a>**`CoordinateVariable`**, named as its dimension `d`: an
[`ArrayDocument`](#type-arraydocument) of one dimension, of its length `n`, with the chunk shape
`[min(n, 2^17)]` and the `dimension_names` `[d]`, of regular steps (the index):

| member | value |
|---|---|
| `data_type` | `"uint32"` |
| `codecs` | `[{"name": "numcodecs.delta", "configuration": {"dtype": "<u4"}}, {"name": "bytes", "configuration": {"endian": "little"}}, {"name": "gzip", "configuration": {"level": 6}}]` |
| `attributes` | `units` (string), `scale_factor` (`s`, number), `add_offset` (`o`, number) |
| a chunk's bytes | its indexes, delta-coded, as little-endian `uint32`, in one gzip member |

**Equivalence.** The dataset layout is compared entry for entry with the rest of the hierarchy
([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)): its coordinate values are the
numbers the convention computes, in binary64, from the header's values, with the operations it
gives in their order, so that every producer writes the same values. A deflated coordinate chunk is
the one place a producer compresses bytes it computed, and deflate streams differ between encoders,
so such chunks are compared by the indexes they decode to, not byte for byte.
