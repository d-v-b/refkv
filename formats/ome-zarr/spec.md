# OME-Zarr

The OME-Zarr 0.5 layout of an OME-Zarr 0.4 hierarchy on Zarr v2 storage,
and its attributes. It builds on the [Zarr v2 convention](../zarr2/spec.md).
The rules it shares with refkv's other conventions are stated in
[Part 3](#part-3-the-conventions-general-rules), for it alone. How
refkv produces this layout as a reference store from a listed store is the
OME-Zarr profile, [Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `b74ea302-65bb-49ae-b81f-f9bb52cd4eed` ·
Schema: [schema.json](schema.json)

Changes: [changes/ome-zarr/](changes/), one file per change.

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
   hierarchy references the source's bytes, whole ([§16](#16-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is on the source metadata node ([§12](#12-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

This convention gives a layout only to the hierarchies that meet its
requirements. Where it says that "the input is rejected", or that
something MUST hold, a hierarchy that fails has no layout under this
convention, and the profile rejects it.

The other conventions describe data that is not Zarr. This one is a
different use of refkv: **format migration without copying data**. Its input
is already Zarr: an OME-Zarr 0.4 hierarchy
([OME-NGFF 0.4](https://ngff.openmicroscopy.org/0.4/)) on Zarr v2 storage.
Its output is the same data as OME-Zarr 0.5
([OME-NGFF 0.5](https://ngff.openmicroscopy.org/0.5/)) on Zarr v3. Every
chunk is referenced in place, unchanged; only the metadata is rewritten.
The archive is a few hundred bytes per chunk, and a reader of OME-Zarr 0.5
reads the 0.4 dataset through it without the dataset being copied or
changed.

The convention requires of the input what OME-NGFF 0.4 requires (MUST)
that the output needs to be a correct OME-Zarr 0.5 dataset ([§4](#4-validation)). What 0.4
only recommends (SHOULD) is not required.

Why the chunks can stay where they are: OME-Zarr 0.5 allows every feature
of Zarr v3, "including codecs, chunk grids, chunk key encodings, data types
and storage transformers", unless it disallows one (OME-NGFF 0.5, §1
"Storage format"), and it disallows none of those used here. Zarr v3
defines the `v2` chunk key encoding
([Zarr v3 core specification, chunk key encodings](https://zarr-specs.readthedocs.io/en/latest/v3/chunk-key-encodings/v2/index.html)),
whose keys are exactly Zarr v2's for either separator, and its `transpose`,
`bytes`, `gzip`, `zstd` and `blosc` codecs, with zarr-python's `numcodecs.*` codecs and `vlen-utf8`,
decode every chunk that [the Zarr v2 convention §3](../zarr2/spec.md#3-arrays) accepts.

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)), those of
the [Zarr v2 convention's layout](../zarr2/spec.md#layout) with this convention's types, and its OME entries:

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`OmeZarrGroup`](#type-omezarrgroup) | the root, when the store's root is a group ([§2](#2-hierarchy)) |
| `zarr.json` | array | [`OmeZarrArray`](#type-omezarrarray) | the root, when the store's root is an array ([§6](#6-arrays)) |
| `zarr.json#/attributes/ome` | attribute | [`OmeZarrOme`](#type-omezarrome) | when the root is an OME group ([§5](#5-group-attributes)) |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | `[C]`, `C` the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"ome-zarr"`, `version` the convention's version, `source.url` the store's URL, ending in `/` |
| `zarr.json#/attributes/refkv_zarrified/ome-zarr` | attribute | [`OmeZarrNode`](#type-omezarrnode) | the root's source metadata ([§8.1](#81-nodes)), when it has any |
| `<path>/zarr.json` | group | [`OmeZarrGroup`](#type-omezarrgroup) | every other group, implicit or explicit, OME group or not ([§2](#2-hierarchy)) |
| `<path>/zarr.json` | array | [`OmeZarrArray`](#type-omezarrarray) | every other array ([§6](#6-arrays)) |
| `<path>/zarr.json#/attributes/ome` | attribute | [`OmeZarrOme`](#type-omezarrome) | every other OME group's ([§5](#5-group-attributes)) |
| `<path>/zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | `[C]`, `C` the CMO of [§1](#1-declaration), on a node that has source metadata |
| `<path>/zarr.json#/attributes/refkv_zarrified` | attribute | [`NodeProperty`](#type-nodeproperty) | `{"ome-zarr": S}`, on a node that has source metadata ([§1](#1-declaration)) |
| `<path>/zarr.json#/attributes/refkv_zarrified/ome-zarr` | attribute | [`OmeZarrNode`](#type-omezarrnode) | `S`, the node's source metadata ([§8.1](#81-nodes)) |
| `<chunk>` | chunk | [`Zarr2Object`](../zarr2/spec.md#type-zarr2object) | each present chunk of the root, when it is an array ([§7](#7-chunks-and-ome-xml)) |
| `<path>/<chunk>` | chunk | [`Zarr2Object`](../zarr2/spec.md#type-zarr2object) | each present chunk of the array at `<path>` ([§7](#7-chunks-and-ome-xml)) |
| `OME/METADATA.ome.xml` | object | [`Zarr2Object`](../zarr2/spec.md#type-zarr2object) | the OME-XML of a collection at the root, at its own key, when the store has it and its size is not 0 ([§7](#7-chunks-and-ome-xml)) |
| `<path>/OME/METADATA.ome.xml` | object | [`Zarr2Object`](../zarr2/spec.md#type-zarr2object) | the OME-XML of the collection at `<path>`, likewise ([§7](#7-chunks-and-ome-xml)) |
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node, when it has source metadata ([§2](#2-hierarchy)). Under a root array, a plain key of the archive |
| `refkv_source/zarr.json#/attributes/refkv_zarrified/ome-zarr` | attribute | [`Zarr2Listing`](../zarr2/spec.md#type-zarr2listing) | `refkv_source`'s source metadata ([§2](#2-hierarchy)) |
| `refkv_source/objects/<k>` | object | [`Zarr2Object`](../zarr2/spec.md#type-zarr2object) | each object that is not empty, not a present chunk's and not [§7](#7-chunks-and-ome-xml)'s OME-XML, a document or an other object, kept whole ([the Zarr v2 convention §5](../zarr2/spec.md#5-other-objects)), OME-XML elsewhere than [§7](#7-chunks-and-ome-xml)'s included |

| placeholder | value |
|---|---|
| `<path>` | a node's path, the path of a directory of the store ([the Zarr v2 convention §2](../zarr2/spec.md#2-nodes)); it stands for one or more segments |
| `<chunk>` | a chunk key of the array ([the Zarr v2 convention §3.2](../zarr2/spec.md#32-chunks)): `0` for an array of no dimensions; otherwise its `n` indexes, in decimal, joined by its separator `s`, so one segment when `s` is `"."` and `n` segments when it is `"/"` |
| `<k>` | the object's key, its last segment escaped ([§16](#16-the-sources-bytes)); it stands for one or more segments |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source
metadata ([§8](#8-source-metadata)), if it has any, as the member `"ome-zarr"`, and so does
`refkv_source` when it has source metadata ([§2](#2-hierarchy)). Every other node that has source
metadata declares it with `{"ome-zarr": S}`. Its CMO is:

```json
{
  "uuid": "b74ea302-65bb-49ae-b81f-f9bb52cd4eed",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/ome-zarr/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/ome-zarr/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a OME-Zarr source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables) says how to read
this and the other type tables), with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"b74ea302-65bb-49ae-b81f-f9bb52cd4eed"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/ome-zarr/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-ome-zarr-v<N>/formats/ome-zarr/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/ome-zarr/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-ome-zarr-v<N>/formats/ome-zarr/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a OME-Zarr source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, its tags and the URLs at each, and what a reader does with a version it
does not know, are those of [spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and
versions**.

## 2. Hierarchy

The nodes, the arrays and the chunks are [the Zarr v2 convention](../zarr2/spec.md)'s. Every rule of [the Zarr v2 convention §2–§3](../zarr2/spec.md#2-nodes)
applies, with the same rejections: the candidates and nodes (explicit and
implicit groups, arrays, nothing read inside an array), the `.zgroup`,
`.zarray` and `.zattrs` documents, each array's `zarr.json` (shape, data
type, chunk grid, the `v2` chunk key encoding with the array's separator,
fill value, codecs and attributes), and its chunk keys and chunk objects;
and so do its rules for source metadata ([§4](../zarr2/spec.md#4-source-metadata))
and other objects ([§5](../zarr2/spec.md#5-other-objects)), except where
this convention says otherwise. The hierarchy has the same keys as the Zarr
v2 convention's hierarchy, except that [§7](#7-chunks-and-ome-xml)'s OME-XML objects keep their own
keys, and the same `zarr.json` documents except for:

- the attributes of OME groups ([§5](#5-group-attributes)), and their source metadata ([§8](#8-source-metadata));
- the member `dimension_names` of image levels ([§6](#6-arrays)).

Every other node, called **not OME** here, is converted by [the Zarr v2 convention](../zarr2/spec.md) unchanged:
implicit groups, explicit groups without OME members (such as the row
groups of a plate, or a group of tables next to an image), and arrays that
are not image levels, with their source metadata ([§8](#8-source-metadata)). The objects that are
not part of [the Zarr v2 convention](../zarr2/spec.md)'s nodes or chunks
are its other objects, kept whole under `refkv_source/objects/` with the node documents
([the Zarr v2 convention §5](../zarr2/spec.md#5-other-objects)), except
[§7](#7-chunks-and-ome-xml)'s.

**Empty objects, ignored keys and `refkv_source`.** They are
[the Zarr v2 convention §5](../zarr2/spec.md#5-other-objects)'s: the empty objects have no entry and
their keys are `refkv_source`'s member `empty`, the ignored keys its member `ignored`, and a node
at `refkv_source`, or below it, rejects the input. When either member is present, `refkv_source`
declares this convention with the source metadata `{"empty": E, "ignored": I}` (that is,
`{"ome-zarr": {"empty": E, "ignored": I}}`), a [`Zarr2Listing`](../zarr2/spec.md#type-zarr2listing).
Everything else the store holds is in its objects' bytes, which the hierarchy references
([§16](#16-the-sources-bytes)).

### 2.1 Groups that are not OME

An array that [the Zarr v2 convention §3.4](../zarr2/spec.md#34-arrays-that-are-not-presented) leaves out
is left out here too, and recorded in the same way. A group that needs one is **not OME**, and
keeps its place in the hierarchy as a group like any other:

| group | is not OME when |
|---|---|
| an image | a dataset of a multiscale names an array that is not presented, or one with a trailing axis, whose extra axis no axis of the multiscale names |
| a labels group | it lists a label image that is not OME |
| a label image | its `source.image` names an image that is not OME |
| a well | it lists a field that is not OME |
| a plate | it lists a well that is not OME |
| the group `C/OME` with `series` | it lists an image that is not OME |
| a collection | an image whose name is a number below it is not OME, or its group `OME` is not |

Each is tested until none is left that names one. Then the group's OME members are not read, so
[§4](#4-validation) does not check them: the group is one of the others that [§2](#2-hierarchy) calls
not OME, and its whole `.zattrs` is its source metadata ([§8](#8-source-metadata)). Its reason is in the
root's source metadata, as `not_ome` ([`OmeZarrNode`](#type-omezarrnode)). An image whose level has
no array at all still rejects the input ([§4](#4-validation)): that is a mistake of the store's, and
an array left out is not.

<a id="type-omezarrnotome"></a>**`OmeZarrNotOme`**, a group that is not OME:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the group's path |
| `reason` | string | required | what it names that is not OME or not presented |

## 3. OME groups

A **relative path** is a string of one or more segments separated by `/`,
none of them empty, `.` or `..`; relative to a group at path `G`, it names
the node at `G` joined with it ([the Zarr v2 convention §2](../zarr2/spec.md#2-nodes)). An **image** is an explicit group
whose attributes have the member `multiscales`.

The **OME members** are `multiscales`, `omero`, `labels`, `image-label`,
`plate`, `well` and `bioformats2raw.layout`. An **OME group** is an
explicit group whose attributes have at least one of them, or whose path is
`C/OME` (`OME` when `C` is the root) for a group `C` whose attributes have
`bioformats2raw.layout`, when its attributes have the member `series` (then
`series` is an OME member of that group too: OME-NGFF 0.4 §3.2 puts it
there).

An explicit group whose attributes have a member `ome` rejects the input
(its output would mix an existing `ome` with the converted one, and
OME-NGFF 0.5 requires one version in a hierarchy).

The groups are:

| group | what it is |
|---|---|
| **image** | a group with `multiscales` |
| **labels group** | a group with `labels` |
| **label image** | an image that a labels group lists, or a group with `image-label` |
| **plate** | a group with `plate` |
| **well** | a group with `well`; the **fields** of a well are the images its `images` list |
| **collection** | a group with `bioformats2raw.layout` |

A group may be several of these at once (a bioformats2raw collection is
often a plate too); each applies.

## 4. Validation

Each rule below is a requirement of OME-NGFF 0.4 (section numbers are
OME-NGFF 0.4's) that OME-Zarr 0.5 also has; an input that breaks one is
rejected. "Integer" is an integer of [spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents). The rules apply to every OME group,
wherever it is in the hierarchy, and a rule's position in this list does
not matter ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), evaluation order).

**Versions.** The member `version` of a multiscale (an element of
`multiscales`), and of `plate`, `well` and `image-label`, MUST be the
string `"0.4"` when it is present. (It is optional in 0.4: the member is a
SHOULD. Another version is not converted, and 0.5 requires one version in a
hierarchy.)

**Images** (OME-NGFF 0.4 §3.1, §3.3, §3.4). For each image at path `G`:

- I1. `multiscales` is a nonempty array of objects.
- For each multiscale `m`, with `n` its number of axes:
  - I2. `axes` is an array of 2 to 5 objects; each axis's member `name` is
    a string, and the names are distinct.
  - I3. Each axis's member `type` is absent, `null` or a string. The axis
    is a **space** axis if `type` is `"space"`, a **time** axis if it is
    `"time"`, and an **other** axis otherwise (a channel axis, a custom
    type, `null` or no type: 0.4 allows "one additional entry of
    type:channel or a null / custom type"). In order, the axes are at most
    one time axis, then at most one other axis, then 2 or 3 space axes.
  - I4. `datasets` is a nonempty array of objects; each one's member `path`
    is a relative path naming an array (a node of the [Zarr v2 convention §2](../zarr2/spec.md#2-nodes), not a group or a
    directory) under `G`, with `n` dimensions.
  - I5. Each dataset's `coordinateTransformations` is an array of one or
    two objects: the first has `type` `"scale"` and `scale`, an array of
    `n` numbers; the second, if there is one, has `type` `"translation"`
    and `translation`, an array of `n` numbers. (So a translation before
    the scale, an `identity`, or a third transformation rejects.)
    Transformations given by `path` instead of a vector (0.4 allows "binary
    data at a location in this container", in a format it does not
    define) are not supported and reject the input.
  - I6. `m`'s own `coordinateTransformations`, if `m` has the member,
    follows I5.
  - I7. The datasets are ordered from highest resolution to lowest (0.4:
    "from largest (i.e. highest resolution) to smallest"): along every
    axis, each dataset's scale is at least the previous dataset's.
- I8. No array is a level of two multiscales whose axis names differ (0.5
  gives each level the `dimension_names` of its image, [§6](#6-arrays), which cannot
  be two lists). Here a multiscale's levels are the arrays its kept datasets
  name (all of them, except for label images, L7).

The member `unit` of an axis is not read: 0.4 says an axis SHOULD have one,
and it SHOULD be a UDUNITS-2 name. The members `name`, `type` and
`metadata` of a multiscale are SHOULDs and are not read either.

**omero** (OME-NGFF 0.4 §3.5). For each OME group with `omero`:

- O1. `omero` is an object whose member `channels` is an array of objects;
  each channel's `color` is a string of 6 hexadecimal digits, and its
  `window` an object whose members `min`, `max`, `start` and `end` are
  numbers.

**Labels** (OME-NGFF 0.4 §3.6, §3.7). For each labels group at path `L` and each group
with `image-label`:

- L1. `labels` is an array of relative paths, each naming an image under
  `L`.
- L2. `image-label` is an object, and its group is an image ("image-label
  groups MUST also contain multiscales metadata").
- L3. `colors`, if present, is an array of objects whose member
  `label-value` is an integer, distinct across `colors`; a color's `rgba`,
  if present, is an array of 4 integers from 0 to 255.
- L4. `properties`, if present, is an array of objects whose member
  `label-value` is an integer.
- L5. `source`, if present, is an object whose member `image`, if present,
  is a string.

For each label image `X`, its **source image** is its `image-label`'s
`source.image` resolved against `X`'s path (segments `..` remove a segment,
`.` and empty ones are skipped), or `../../` resolved the same way if `X`
has no `source.image` (0.4's default):

- L6. A `source.image` that is given names an image (resolved within the
  store).
- L7. If the source image is an image, let `N` be the number of datasets
  of its first multiscale. Each multiscale of `X` has at least `N`
  datasets; fewer rejects the input. A multiscale with more than `N` keeps
  only its first `N` datasets, in order: the others are **dropped**.
  (0.4 and 0.5 both say "the two datasets series MUST have the same number
  of entries". omero-zarr, which wrote the IDR's OME-Zarr 0.4 data, gives
  every label image one level more than its image, so that rule would
  reject every labelled image the IDR publishes; dropping the extra levels
  instead makes the output satisfy 0.5 without losing an array, since the
  dropped ones stay in the hierarchy, [§6](#6-arrays).) When the source is not an
  image, every dataset is kept.
- L8. Every level of `X` that a kept dataset names has an integer data
  type (`int8` to `uint64`; 0.4: "only integer values are supported"; 0.5
  requires it).

The checks of I1–I7 apply to every dataset, dropped or not: a dropped
dataset is still part of a 0.4 document the input must get right.

**Plates and wells** (OME-NGFF 0.4 §3.8, §3.9). For each plate at path `P`:

- P1. `plate` is an object; `columns` and `rows` are arrays of objects
  whose member `name` is a string of one or more ASCII letters and digits,
  the names distinct within each array.
- P2. `wells` is an array of objects; each well's `rowIndex` and
  `columnIndex` are integers indexing `rows` and `columns`, and its `path`
  is the string `<row name>/<column name>` of those two; the path names a
  well (an explicit group with `well`) under `P`.
- P3. `acquisitions`, if present, is an array of objects; each `id` is an
  integer of at least 0, distinct; `maximumfieldcount`, if present, an
  integer of at least 1; `name` and `description`, if present, strings;
  `starttime` and `endtime`, if present, integers.
- P4. `field_count`, if present, is an integer of at least 1, and `name`,
  if present, a string.

For each well at path `W`:

- P5. `well` is an object whose member `images` is an array of objects;
  each one's `path` is a string of one or more ASCII letters and digits,
  the paths distinct, and names an image under `W` (a field); its
  `acquisition`, if present, is an integer.
- P6. When the well is listed by a plate that has `acquisitions`: each
  field's `acquisition`, if present, is the `id` of one of them, and when
  there is more than one acquisition every field has an `acquisition`.

**Collections** (OME-NGFF 0.4 §3.2). For each collection at path `C`:

- B1. `bioformats2raw.layout` is the integer 3.
- B2. If the OME group `C/OME` has `series`: it is an array of relative
  paths, each naming an image under `C`.
- B3. Otherwise, if `C` has no `plate`: the images whose paths are `C`
  joined with a decimal number (no leading zeros) are numbered `0`, `1`,
  …, `k − 1` for some `k ≥ 1` ("consecutively numbered groups starting
  from 0").

## 5. Group attributes

The attributes of an OME group whose `.zattrs` is `A` are the member
`ome`, and the declaration of [§1](#1-declaration) with the group's source metadata ([§8](#8-source-metadata)),
when it has any. `ome` is:

```json
{"version": "0.5", "multiscales": [...], "omero": ..., ...}
```

which has, for each OME member `k` of `A`, the member `k` with `A`'s value
changed only as its type says:

<a id="type-omezarrome"></a>**`OmeZarrOme`**, an OME group's `ome`, its members in this order:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of object | optional | when `A` has it: each multiscale without its member `version` (0.5 has no per-multiscale version; the hierarchy's version is `ome.version`), and, for a multiscale of a label image that has dropped datasets (L7), with `datasets` its first `N` elements, each unchanged (path and `coordinateTransformations` as written). Nothing else of the multiscale changes: its axes and its own `coordinateTransformations` apply to the kept levels as before |
| `omero` | object | optional | when `A` has it: the object without its member `version`, if it has one |
| `labels` | array of string | optional | when `A` has it: unchanged |
| `image-label` | object | optional | when `A` has it: the object without its member `version`, if it has one |
| `plate` | object | optional | when `A` has it: the object without its member `version`, if it has one |
| `well` | object | optional | when `A` has it: the object without its member `version`, if it has one |
| `bioformats2raw.layout` | integer | optional | when `A` has it: unchanged (3) |
| `series` | array of string | optional | when `A` has it, on a collection's `OME` group ([§3](#3-ome-groups)): unchanged |

0.5 dropped the `version` of `omero`, `image-label`, `plate` and `well`: its examples, and its
JSON schemas, have none.

**The inverse.** The 0.4 value that `ome` gives back for each of its
members `k` but `version` is, when `k` is not **unversioned** (listed in
the group's source metadata `U`, [§8](#8-source-metadata)):

| `k` | the value given back |
|---|---|
| `multiscales` | each multiscale with the member `"version": "0.4"` added (0.4 asks each multiscale for one, as a SHOULD) |
| `omero`, `image-label`, `plate` and `well` | the object with the member `"version": "0.4"` added (0.4 asks `image-label`, `plate` and `well` for one, as a SHOULD, and its `omero` example has one) |
| `labels`, `bioformats2raw.layout` and `series` | the value (0.4 gives these no version) |

and, when `k` is unversioned, the value of `ome`'s member unchanged (each
multiscale, or the object, without a `version`).

A member `k` of `A` is unversioned when it is:

| `k` | unversioned when |
|---|---|
| `multiscales` | no multiscale has the member `version`, and none of them has dropped datasets (L7) |
| `omero`, `image-label`, `plate` or `well` | the object has no member `version` |

An OME member of `A` is **given back** when the inverse of its member of
`ome` equals it, as a JSON value. As `ome` differs from `A` only by the
`version` members and the dropped datasets, this is so exactly when:

| `k` | given back when |
|---|---|
| `multiscales` | none of the multiscales has dropped datasets (L7), and either every multiscale has the member `version` and it is the string `"0.4"`, or none has the member `version` (it is unversioned) |
| `omero`, `image-label`, `plate` and `well` | the object has the member `version` and it is the string `"0.4"`, or it has no member `version` (it is unversioned) (for `image-label`, `plate` and `well`, [§4](#4-validation) allows only `"0.4"` or no version; for `omero`, which [§4](#4-validation) does not check, any other value is not given back) |
| `labels`, `bioformats2raw.layout` and `series` | always |

A member that is not given back (one with another `omero` version,
`multiscales` of which only some have a `version`, or `multiscales` with
dropped datasets) is kept whole, as written, in the group's attributes in
its source metadata ([§8](#8-source-metadata));
so is every member of `A` that is not an OME member (for example
`_creator`, or a user's own). So the group's `.zattrs` is recovered as the
inverse of each member of `ome`, with the members of the kept attributes
set over them. A group that is not an OME group keeps its whole `.zattrs`,
as in the [Zarr v2 convention](../zarr2/spec.md#4-source-metadata).

<a id="type-omezarrgroup"></a>**`OmeZarrGroup`**, a group's `zarr.json`: a
[`Zarr2Group`](../zarr2/spec.md#type-zarr2group) with these members:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | for an OME group, the member `ome`, an [`OmeZarrOme`](#type-omezarrome), first; then, on the root and on a group that has source metadata ([§8](#8-source-metadata)), the members of a [`Declaration`](#type-declaration) of this convention ([§1](#1-declaration)); `{}` for a group that is neither |

## 6. Arrays

OME-NGFF 0.5 requires every level of an image to have `dimension_names`
equal to the image's axis names (OME-NGFF 0.5 §3: "MUST be included in the
zarr.json of the Zarr array of a multiscale level and MUST match the names
in the axes metadata"). Each array that is a level of a multiscale (the
array a kept dataset's path names, label images included) gets the member
`"dimension_names"`: that multiscale's axis names, in order. By I8 every
multiscale of which it is a level gives the same names. No other array gets
`dimension_names`; in particular the arrays of dropped datasets (L7) stay in
the hierarchy as plain arrays, converted by [the Zarr v2 convention](../zarr2/spec.md) alone (nothing in 0.5 makes
an array that is not a level carry dimension names). The array's attributes are
its source metadata ([§8](#8-source-metadata)).

<a id="type-omezarrarray"></a>**`OmeZarrArray`**, an array's `zarr.json`: the members of a
[`Zarr2Array`](../zarr2/spec.md#type-zarr2array), with `attributes` replaced and `dimension_names`
added (a level of a multiscale has `dimension_names`, which a `Zarr2Array` does not):

| member | type | presence | value |
|---|---|---|---|
| `dimension_names` | array of string | optional | present only for a level of a multiscale: that multiscale's axis names, in order; after `codecs` |
| `attributes` | object | required | the members of a [`Declaration`](#type-declaration) of this convention ([§1](#1-declaration)), with the array's source metadata ([§8](#8-source-metadata)), when it has any (and on the root, which always declares the convention); otherwise `{}` |

## 7. Chunks and OME-XML

The chunks are the [Zarr v2 convention](../zarr2/spec.md#32-chunks)'s,
under their own keys: the arrays keep the `v2` chunk key encoding with
their own separator.

A bioformats2raw collection SHOULD hold its OME-XML metadata in
`OME/METADATA.ome.xml`, which OME-Zarr 0.5 keeps at the same place. For each
collection `C`, the object `C/OME/METADATA.ome.xml` (`OME/METADATA.ome.xml`
for the root), if the store has it and its size is not 0, is in the
hierarchy under that key, as the object is. It is not read. (An empty one
holds nothing: it is one of [the Zarr v2 convention §5](../zarr2/spec.md#5-other-objects)'s empty objects,
which `refkv_source`'s member `empty` names.) (The
group `OME` itself is a node only if it has a `.zgroup`; the object is kept
either way.) Every other object that is not a node's document or a chunk,
OME-XML elsewhere included, is one of the
[Zarr v2 convention](../zarr2/spec.md#5-other-objects)'s other objects,
kept whole under `refkv_source/objects/`.

## 8. Source metadata

### 8.1 Nodes

A node's source metadata `S` ([§12](#12-attributes)) is
the [Zarr v2 convention](../zarr2/spec.md#4-source-metadata)'s,
`{"attributes": A, "metadata": M}`, with a third member for an OME group,
`{"attributes": A, "metadata": M, "unversioned": U}`, each member present
only when it is not empty, with the same `M` (the members of `.zgroup` or
`.zarray` that the `zarr.json` does not reproduce) and the same rule for
numbers (an integer literal is kept exactly), except that the attributes
`A` of an OME group are only the members of its `.zattrs` that [§5](#5-group-attributes) does not
give back: `ome` ([§5](#5-group-attributes)) is a translation, and `A` keeps what it cannot give
back. `U` is the array of the names of the group's unversioned members
([§5](#5-group-attributes)), in the order `multiscales`, `omero`, `image-label`, `plate`,
`well`: so a member that 0.4 allowed to have no version is given back
from `ome` by name, not copied whole. (`U` is not a member of `M`, whose
members are the `.zgroup`'s own.) Every other node's `A` is its whole
`.zattrs`. A node with none of them has no source metadata; in particular
an OME group whose `.zattrs` has only OME members of version `"0.4"` (a
typical image or well), and whose `.zgroup` has only `zarr_format`, has
none, and does not declare the convention unless it is the root.

<a id="type-omezarrnode"></a>**`OmeZarrNode`**, a node's `S`:

| member | type | presence | value |
|---|---|---|---|
| `attributes` | object | optional | `A`, present when not empty: for an OME group, the members of its `.zattrs` that [§5](#5-group-attributes) does not give back, as written; for every other node, its whole `.zattrs`, as the Zarr v2 convention's [`Zarr2Node`](../zarr2/spec.md#type-zarr2node) has it |
| `metadata` | [`Zarr2Metadata`](../zarr2/spec.md#type-zarr2metadata) | optional | `M`, present when not empty: the members of `.zgroup` or `.zarray` that the `zarr.json` does not reproduce, as the Zarr v2 convention's |
| `unversioned` | array of string | optional | `U`, an OME group's, present when not empty: the names of its unversioned members ([§5](#5-group-attributes)), in the order `multiscales`, `omero`, `image-label`, `plate`, `well` |
| `not_presented` | array of [`Zarr2NotPresented`](../zarr2/spec.md#type-zarr2notpresented) | optional | the root's, when an array is left out ([§2.1](#21-groups-that-are-not-ome)), in order of their paths |
| `not_ome` | array of [`OmeZarrNotOme`](#type-omezarrnotome) | optional | the root's, when a group is not OME ([§2.1](#21-groups-that-are-not-ome)), in order of their paths |

## 9. Not checked

This section is informative. This convention does not check:

- what 0.4 says SHOULD (or MAY) be: units, axis types beyond I3, the names
  and `type` of multiscales, `version` members, `field_count` and `name` of
  a plate, every well and label being listed, labels' `colors` existing, and
  the advice on row and column names on case-insensitive file systems;
- what 0.5 requires that 0.4 does not: that groups between a labels group
  and its label images hold no metadata;
- what neither version makes checkable from metadata alone: that each
  dimension of a label equals its image's or is 1, that an image's levels
  shrink in shape as their scales grow, that a field's acquisition count
  matches `maximumfieldcount`, and the OME-XML (`Image` elements matching
  the series).

## 10. Example

The root of the store `https://example.org/i.zarr/`, an image whose multiscale has
`"version": "0.4"`, which `ome` gives back, so that the root has no source
metadata:

```json
{
  "zarr_format": 3,
  "node_type": "group",
  "attributes": {
    "ome": {
      "version": "0.5",
      "multiscales": [
        {
          "axes": [
            {
              "name": "angle",
              "type": "angle",
              "unit": "degree"
            },
            {
              "name": "y",
              "type": "space"
            },
            {
              "name": "x",
              "type": "space"
            }
          ],
          "datasets": [
            {
              "path": "s0",
              "coordinateTransformations": [
                {
                  "type": "scale",
                  "scale": [
                    15.0,
                    1.0,
                    1.0
                  ]
                }
              ]
            }
          ]
        }
      ]
    },
    "zarr_conventions": [
      {
        "uuid": "b74ea302-65bb-49ae-b81f-f9bb52cd4eed",
        "schema_url": "https://d-v-b.github.io/refkv/conventions/ome-zarr/schema.json",
        "spec_url": "https://d-v-b.github.io/refkv/conventions/ome-zarr/",
        "name": "refkv_zarrified",
        "description": "The Zarr layout of a OME-Zarr source zarrified by refkv, and the source's metadata"
      }
    ],
    "refkv_zarrified": {
      "profile": "ome-zarr",
      "version": 0,
      "source": {
        "url": "https://example.org/i.zarr/"
      }
    }
  }
}
```

Its child `nested`, an image whose multiscale has no `version` (0.4 allows
that), so that the multiscale is unversioned: `ome` gives it back as it is,
and the source metadata names it rather than copying it:

```json
{
  "zarr_format": 3,
  "node_type": "group",
  "attributes": {
    "ome": {
      "version": "0.5",
      "multiscales": [
        {
          "axes": [
            {
              "name": "k",
              "type": null
            },
            {
              "name": "y",
              "type": "space"
            },
            {
              "name": "x",
              "type": "space"
            }
          ],
          "datasets": [
            {
              "path": "0",
              "coordinateTransformations": [
                {
                  "type": "scale",
                  "scale": [
                    1,
                    1,
                    1
                  ]
                }
              ]
            }
          ]
        }
      ]
    },
    "zarr_conventions": [
      {
        "uuid": "b74ea302-65bb-49ae-b81f-f9bb52cd4eed",
        "schema_url": "https://d-v-b.github.io/refkv/conventions/ome-zarr/schema.json",
        "spec_url": "https://d-v-b.github.io/refkv/conventions/ome-zarr/",
        "name": "refkv_zarrified",
        "description": "The Zarr layout of a OME-Zarr source zarrified by refkv, and the source's metadata"
      }
    ],
    "refkv_zarrified": {
      "ome-zarr": {
        "unversioned": [
          "multiscales"
        ]
      }
    }
  }
}
```

# Part 2. The profile

The OME-Zarr profile of [spec/zarrify.md](../../spec/zarrify.md) is [§11](#11-ome-zarr-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles). The profile builds on
the Zarr v2 profile ([zarr2.md](../zarr2/spec.md#part-2-the-profile), [zarr2.md §7](../zarr2/spec.md#7-zarr-v2-profile)).

## 11. OME-Zarr profile

The profile was chosen because the store's root has a `.zarray` or a
`.zgroup` and the store declares OME-NGFF 0.4 ([§1.4](../../spec/zarrify.md#14-store-inputs)): that test is this
profile's detector, made before the store is read, and the documents it read are not read again.
The store is read as [zarr2.md §7](../zarr2/spec.md#7-zarr-v2-profile) reads it, integer literals included: its node
documents in one round. Then the test is made again: each document it names that neither the
round nor the detector read (one inside an array, say, of a store named as this profile's input,
[spec/zarrify.md §1.7](../../spec/zarrify.md#17-named-inputs-and-layouts)) is read in a round of its own, a document the
test cannot parse rejects the input, one that cannot be read fails the zarrifier, as in
[zarr2.md §7.2](../zarr2/spec.md#72-chunks-and-other-objects), and a store it does not find OME-NGFF 0.4 in is rejected:
`not an OME-Zarr 0.4 store: the Zarr v2 store format found no OME-NGFF 0.4 image, plate or
bioformats2raw layout at its root`.

### 11.1 Rejection

The input is rejected when a rule of [zarr2.md §7](../zarr2/spec.md#7-zarr-v2-profile) rejects it, and when the
convention gives it no layout: wherever it says that the input is
rejected, or that something MUST hold and it does not (in particular, a
rule of [its §4](#4-validation)). An array that cannot be presented, and a group that needs one, do not
reject it ([the convention §2.1](#21-groups-that-are-not-ome)).

### 11.2 Chunks and OME-XML

Chunks are [zarr2.md §7](../zarr2/spec.md#7-zarr-v2-profile)'s: each nonempty chunk object is an entry under its own key,
referencing the whole object through its own `url` source ([§1.4](../../spec/zarrify.md#14-store-inputs)). Each
OME-XML object of [the convention §7](#7-chunks-and-ome-xml)
is referenced whole in the same way: an entry under its key, with its own
source, in the order of [§1.4](../../spec/zarrify.md#14-store-inputs) among the chunk entries (an object of size 0
has no entry; it is an empty object, which `refkv_source`'s member `empty` names, as an empty
chunk object is). Every other object is as [zarr2.md §7.2](../zarr2/spec.md#72-chunks-and-other-objects)
says; the keys of the empty objects and the ignored keys are `refkv_source`'s source metadata
([the convention §2](#2-hierarchy)).

### 11.3 Summary

This section is informative. Both implementations print a one-line JSON
summary, with these members:

| member | value |
|---|---|
| `groups` | the groups, explicit and implicit |
| `arrays` | the arrays presented |
| `notPresented` | the arrays left out, when there are any |
| `notOme` | the groups that are not OME, when there are any |
| `chunks` | the number of chunk entries |
| `emptyChunks` | the chunk objects of size 0 |
| `objects` | the store's objects |
| `images` | the images |
| `labels` | the label images |
| `droppedLabelLevels` | the datasets L7 drops, over all label images |
| `plates` | the plates |
| `wells` | the wells |
| `fields` | the images wells list |
| `omeXml` | the OME-XML entries |
| `otherObjects` | the other objects ([the Zarr v2 convention §5](../zarr2/spec.md#5-other-objects)) |
| `listingRequests` | the listing's requests |

and the Rust core's counts ([zarr2.md §7.4](../zarr2/spec.md#74-summary)).

### 11.4 The description

This section is not part of the convention. The parser of an OME-Zarr 0.4 store is the Zarr v2
store run's, and its description is that run's
([zarr2.md §7.3](../zarr2/spec.md#73-the-description)), with `profile` `ome-zarr`.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 12. Attributes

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
{"profile": "ome-zarr", "version": N, "source": {"url": "<U>"}, "ome-zarr": S}
```

and on any other node `{"ome-zarr": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§8](#8-source-metadata) specifies, and
[§2](#2-hierarchy) for `refkv_source`: what the store's documents and listing hold for that node,
copied as [§15](#15-source-metadata-as-json) says.

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"ome-zarr"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"ome-zarr"` | [`OmeZarrNode`](#type-omezarrnode) | optional | `S`, the root's source metadata; present only when `S` has at least one member |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"ome-zarr"` | [`OmeZarrNode`](#type-omezarrnode) or [`Zarr2Listing`](../zarr2/spec.md#type-zarr2listing) | required | `S`, the node's source metadata, which has at least one member: `refkv_source`'s is a `Zarr2Listing` |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the store, ending in `/` |

It has no `size`, which only a file input has: the input is a store ([§16](#16-the-sources-bytes)).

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
([§2](#2-hierarchy)). OME-NGFF readers ignore it. Producers SHOULD store its documents so that a
reader fetches them only when it opens the node (refkv writes them with the chunks, not with the
documents read when an archive is opened). The node's `zarr.json` exists only when it has source
metadata (the store's `empty` and `ignored` keys, [§16](#16-the-sources-bytes)). The references
to the source's bytes are under it too, as keys that are not nodes ([§16](#16-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§14](#14-images)) | the OME groups ([§5](#5-group-attributes)): images, labels groups, label images, plates, wells, collections and a collection's `OME` group |
| `zarr_conventions` | [`Declaration`](#type-declaration) | nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, including
attributes a source store had (and the conventions they declare), so it can neither collide with
nor masquerade as the target formats' metadata. A source that is itself such a hierarchy
therefore nests its own record.

## 13. Arrays

Every array's `zarr.json` is defined by this convention and the Zarr v2 convention it builds on:
it is [§6](#6-arrays)'s [`OmeZarrArray`](#type-omezarrarray), a
[`Zarr2Array`](../zarr2/spec.md#type-zarr2array) with `dimension_names` for an image's level. A chunk
whose data the store does not hold has no entry (it reads as the fill value). `refkv_source`'s
`zarr.json` is a `GroupDocument`:

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `{}`, or the members the convention gives: a [`Declaration`](#type-declaration) when the group declares the convention ([§12](#12-attributes)) |

**Codec names.** Every codec the convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own (and its names for numcodecs' codecs). This table lists them, one row per
codec, by name:

| codec | whose name | its Python package |
|---|---|---|
| `blosc` | zarr-python | zarr-python |
| `bytes` | zarr-python | zarr-python |
| `gzip` | zarr-python | zarr-python |
| `numcodecs.bz2` | zarr-python | zarr-python |
| `numcodecs.fixedscaleoffset` | zarr-python | zarr-python |
| `numcodecs.lz4` | zarr-python | zarr-python |
| `numcodecs.lzma` | zarr-python | zarr-python |
| `numcodecs.quantize` | zarr-python | zarr-python |
| `numcodecs.zlib` | zarr-python | zarr-python |
| `transpose` | zarr-python | zarr-python |
| `vlen-utf8` | zarr-python | zarr-python |
| `zstd` | zarr-python | zarr-python |

## 14. Images

An OME group's `zarr.json` is a group whose attributes are the member `ome`, an OME-NGFF 0.5
object, and those of [§12](#12-attributes) (the convention's declaration and property) when the
group declares the convention, and no other member ([§5](#5-group-attributes)). Its OME metadata
is the store's own, migrated: its axes, level paths, `omero` and the rest are the store's 0.4
members with only their versions changed, so [§5](#5-group-attributes) defines them itself
([`OmeZarrOme`](#type-omezarrome)).

## 15. Source metadata as JSON

The convention's source metadata is copied from the store's JSON documents
([§8](#8-source-metadata)), and from its listing ([§2](#2-hierarchy)), not translated from the
source's bytes. Members copied from a JSON document of the source are copied as JSON values, not
translated: their numbers are read as [spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents)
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

## 16. The source's bytes

The convention's hierarchy references the bytes it was made from, under `refkv_source`, and
records nothing of how a producer read them: no structure of the source beyond what the
convention presents. A reader that wants a value the hierarchy does not present reads it from
those bytes, by the Zarr v2 and OME-NGFF 0.4 specifications. The input is a store
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§1.4](../../spec/zarrify.md#14-store-inputs)). Every
object whose size `s` is not 0, and that no other entry of the hierarchy references whole (by a
range of that object from 0, of `s` bytes, as a present chunk's entry, or an OME-XML object's
of [§7](#7-chunks-and-ome-xml), does), is the entry `refkv_source/objects/<k>`, `k` its key
escaped (below), a reference whose single range is the whole object. The keys of the objects of
size 0 are the member `empty` of `refkv_source`'s source metadata ([§12](#12-attributes)), and
the keys the listing ignores and records ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs))
its member `ignored`, each in ascending order of their UTF-8 bytes, and each present only when it
is not empty. So every object of the store is referenced whole, in one range, by an entry, or
named in `empty`, and the listing is recovered from the hierarchy.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node ([§12](#12-attributes)), present when it has source metadata: at least its `empty` or `ignored` member |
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
`refkv_source` or below it rejects the input ([§2](#2-hierarchy)).
