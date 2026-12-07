# Zarr v3

The Zarr v3 layout of a Zarr v3 hierarchy, and its attributes. The rules this convention shares
with refkv's other conventions are stated in [Part 3](#part-3-the-conventions-general-rules), for
it alone. How refkv
produces this layout as a reference store from a listed store or a zip file is the Zarr v3
profile, [Part 2](#part-2-the-profile) below. It covers the native Zarr inputs of
[d-v-b/refkv#271](https://github.com/d-v-b/refkv/issues/271), measured against VirtualiZarr's
`ZarrParser` and `ZippedZarrParser`.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `95203d0a-6586-426a-b920-3db2f4f1e97e` ·
Schema: [schema.json](schema.json)

Changes: [changes/zarr3/](changes/), one file per change.

Added 2026-11-05.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§11](#11-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is on the source metadata node ([§8](#8-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

This convention gives a layout only to the hierarchies that meet its requirements. Where it says
that "the input is rejected", or that something MUST hold, a hierarchy that fails has no layout
under this convention, and the profile rejects it. A node below the root that fails
[§2](#2-nodes) or [§3](#3-arrays) is the one exception: it is left out, and the rest of the
hierarchy has its layout ([§3.3](#33-nodes-that-are-not-presented)).

A Zarr v3 hierarchy (the Zarr storage specification, version 3) is a tree of groups and arrays,
each with a `zarr.json` document; an array's chunks are objects at the keys its chunk key
encoding gives. The source is already the target format, so the output is the hierarchy itself:
a node at the path of every node, whose `zarr.json` is the store's own, and each array's chunks
its chunk objects, referenced whole, under the same keys. The convention adds its declaration to
the attributes, moves into the source metadata the two attributes that would collide with it
([§4](#4-source-metadata)), and drops consolidated metadata, which would describe the store and
not the hierarchy ([§2](#2-nodes)). It decodes nothing: codecs, data types, fill values and chunk
grids pass through as written ([§3](#3-arrays)), so an array reads through the output exactly as
it reads from the store. Every other object of a listed store, its documents among them, is kept
whole under `refkv_source`, as a zip file is ([§5](#5-other-objects)).

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`Zarr3Node`](#type-zarr3node) | the root, when the store's root is a group ([§2](#2-nodes)) |
| `zarr.json` | array | [`Zarr3Node`](#type-zarr3node) | the root, when the store's root is an array ([§3](#3-arrays)) |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | `[C, …]`, `C` the CMO of [§1](#1-declaration), then the root's own CMOs, if it keeps them in place ([§4](#4-source-metadata)) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"zarr3"`, `version` the convention's version, `source.url` the store's URL, ending in `/`, or the zip file's URL, with `source.size` the zip file's size |
| `zarr.json#/attributes/refkv_zarrified/zarr3` | attribute | [`Zarr3Source`](#type-zarr3source) | the root's source metadata ([§4](#4-source-metadata)), when it has any |
| `<path>/zarr.json` | group | [`Zarr3Node`](#type-zarr3node) | every other group, implicit or not ([§2](#2-nodes)) |
| `<path>/zarr.json` | array | [`Zarr3Node`](#type-zarr3node) | every other array that is presented ([§3](#3-arrays)) |
| `<path>/zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | `[C, …]`, on a node that has source metadata |
| `<path>/zarr.json#/attributes/refkv_zarrified` | attribute | [`NodeProperty`](#type-nodeproperty) | `{"zarr3": S}`, on a node that has source metadata ([§1](#1-declaration)) |
| `<path>/zarr.json#/attributes/refkv_zarrified/zarr3` | attribute | [`Zarr3Source`](#type-zarr3source) | `S`, the node's source metadata ([§4](#4-source-metadata)) |
| `<chunk>` | chunk | [`Zarr3Object`](#type-zarr3object) | each present chunk of the root, when it is an array ([§3.2](#32-chunks)) |
| `<path>/<chunk>` | chunk | [`Zarr3Object`](#type-zarr3object) | each present chunk of the presented array at `<path>` ([§3.2](#32-chunks)) |
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node, when it has source metadata ([§5](#5-other-objects)). Under a root array, a plain key of the archive |
| `refkv_source/zarr.json#/attributes/refkv_zarrified/zarr3` | attribute | [`Zarr3Listing`](#type-zarr3listing) | `refkv_source`'s source metadata ([§5](#5-other-objects)) |
| `refkv_source/file` | object | [the reference `(0, 0, Z)`](#table-source) | a zip file's bytes, whole ([§5](#5-other-objects), [§11](#11-the-sources-bytes)) |
| `refkv_source/objects/<k>` | object | [`Zarr3Object`](#type-zarr3object) | each object of a listed store that is not empty and not a present chunk's, a node's `zarr.json` or an other object, kept whole ([§5](#5-other-objects), [§11](#11-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<path>` | a node's path, the path of a directory of the store ([§2](#2-nodes)); it stands for one or more segments |
| `<chunk>` | a chunk key of the array ([§3.1](#31-chunk-grids-and-chunk-keys)); it stands for one or more segments |
| `<k>` | the object's key, its last segment escaped ([§11](#11-the-sources-bytes)); it stands for one or more segments |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source metadata
([§4](#4-source-metadata)), if it has any, as the member `"zarr3"`, and so does `refkv_source`
when it has source metadata ([§5](#5-other-objects)). Every other node that has
source metadata declares it with `{"zarr3": S}`. Its CMO is:

```json
{
  "uuid": "95203d0a-6586-426a-b920-3db2f4f1e97e",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/zarr3/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/zarr3/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a Zarr v3 source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables) says how to read
this and the other type tables), with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"95203d0a-6586-426a-b920-3db2f4f1e97e"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/zarr3/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-zarr3-v<N>/formats/zarr3/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/zarr3/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-zarr3-v<N>/formats/zarr3/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a Zarr v3 source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, its tags and the URLs at each, and what a reader does with a version it
does not know, are those of [spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and
versions**.

## 2. Nodes

The **candidates** are the directories `D` (the root included) for which the store has an object
`D/zarr.json` (`zarr.json` for the root). A store whose root is not a candidate is rejected (`not
a Zarr v3 store: the root has no zarr.json`). Candidates are classified from the root down (in
order of their number of segments, then of their paths):

- a candidate inside an array or inside a node that is not presented
  ([§3.3](#33-nodes-that-are-not-presented)) is **not a node**, and its `zarr.json` is one of
  [§5](#5-other-objects)'s other objects;
- otherwise it is a **node**: an array or a group, as its `zarr.json` says, or a node that is not
  presented.

Every directory that is a proper ancestor of a node, and is not one itself, is an **implicit
group**: its `zarr.json` is `{"zarr_format": 3, "node_type": "group", "attributes": {}}`. (Zarr
v3 has no implicit groups; the output gives the node a document, as the Zarr v2 convention does,
so that every reader can walk to the nodes below it. The source's bytes, which the hierarchy
references ([§5](#5-other-objects)), say the store had none.) No other directory is a node.

A node's `zarr.json` is read as JSON ([spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents)).
It MUST be an object with these members:

| member | MUST be |
|---|---|
| `zarr_format` | the integer 3 |
| `node_type` | `"array"` or `"group"` |
| `attributes` | absent, or an object |

and an array's MUST meet [§3](#3-arrays). Its other members are not read.

<a id="type-zarr3node"></a>**`Zarr3Node`**, a node's `zarr.json` in the output: the store's
`zarr.json`, every member as written and in its order, but

| member | value |
|---|---|
| `attributes` | the attributes kept in place ([§4](#4-source-metadata)), then, on a node that declares the convention, its [`Declaration`](#type-declaration): `zarr_conventions` is `C` followed by the CMOs the node keeps in place, if any, and `refkv_zarrified` is last. A node without `attributes` gets the member, last |
| `consolidated_metadata` | absent: it is left out |

**Consolidated metadata.** zarr-python writes a group's consolidated metadata as the member
`consolidated_metadata` of its `zarr.json`. It is never read: nodes come from the listing and
documents from their own objects, so stale consolidated metadata cannot change the output, and
the output leaves the member out, since it would describe the store's documents and not the
hierarchy's. The document it was in is kept whole ([§5](#5-other-objects)).

## 3. Arrays

An array's `zarr.json` MUST have these members, or the array is not presented
([§3.3](#33-nodes-that-are-not-presented)):

| member | value |
|---|---|
| `shape` | an array of `n` integers ([spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents)), `0 ≤ n ≤ 32`, each from 0 to 2^53 − 1 |
| `chunk_grid` | a chunk grid of [§3.1](#31-chunk-grids-and-chunk-keys), for `n` dimensions |
| `chunk_key_encoding` | a chunk key encoding of [§3.1](#31-chunk-grids-and-chunk-keys) |
| `storage_transformers` | absent, or an empty array |
| `data_type`, `fill_value` | present |
| `codecs` | a nonempty array |

An extension point (a chunk grid, a chunk key encoding, a codec) is an object whose member `name`
is a string and whose member `configuration`, if present, is an object, or a string, its name
alone.

**What passes through.** The convention checks only what it needs to find an array's chunks: its
shape, chunk grid and chunk key encoding. Everything else is the store's and passes through
unchanged, whatever its value:

- **Codecs.** Every codec, by any name, with any configuration, in its order: zarr-python's
  (`bytes`, `transpose`, `gzip`, `zstd`, `blosc`, `crc32c`, `sharding_indexed`, `vlen-utf8`,
  `vlen-bytes`), the `numcodecs.*` codecs, imagecodecs-zarr's, refkv's own, and codecs no reader
  has. A chunk is referenced whole and never decoded, so a reader decodes it from the output with
  the same codecs it would decode it from the store with, and fails where it would fail there.
  The convention names no codec of its own, so the rule of codec names
  ([§9](#9-arrays)) does not constrain the names that pass through.
- **Data types and fill values**: any, as written, an integer of any number of digits included
  ([§4](#4-source-metadata)).
- **Chunk grids**: `regular` and `rectilinear` ([§3.1](#31-chunk-grids-and-chunk-keys)), with
  their configurations as written. Another grid's chunk keys are not known, so its array is not
  presented.
- `dimension_names`, and any member the Zarr v3 specification does not define, extension members
  with `must_understand` included: a reader meets them as it would in the store.

`storage_transformers` is the exception: a storage transformer changes where a chunk's bytes are,
so an array with one is not presented.

### 3.1 Chunk grids and chunk keys

The array's **chunks along axis `k`**, `m[k]`, by its chunk grid:

| `chunk_grid` | MUST be | `m[k]` |
|---|---|---|
| `regular` | a configuration whose member `chunk_shape` is an array of `n` integers, each from 1 to 2^53 − 1 | `ceil(shape[k] / chunk_shape[k])` |
| `rectilinear` (zarr-extensions) | a configuration whose member `kind` is `"inline"` and whose member `chunk_shapes` is an array of `n` entries; each an integer from 1 to 2^53 − 1, or a nonempty array whose items are each an integer from 1 to 2^53 − 1 or a pair `[s, r]` of such integers | an integer entry `c`: `ceil(shape[k] / c)`; an array, whose sizes (an integer item one size, a pair `r` sizes `s`) MUST total at least `shape[k]`: the number of its sizes, in order, that reach `shape[k]` (sizes past them are not chunks, as zarr-python counts them) |

Any other grid, or a configuration that does not meet its row, means the array is not presented
(the message `chunk grid <name> is not one of <n> dimensions` names both).
(`m[k]` is 0 when `shape[k]` is 0: such an array has no chunk keys.)

The **chunk key encoding** is `default` or `v2`, with the separator `s` that its configuration's
member `separator` gives, which MUST be `"."` or `"/"` (`null` is neither); without the member, `s` is `"/"` for `default`
and `"."` for `v2`. Any other encoding means the array is not presented. The **chunk keys** of the
array at path `D` are `D/` (nothing at the root) followed by:

| encoding | `n = 0` | `n ≥ 1` |
|---|---|---|
| `default` | `c` | `c`, then for each axis `s` and `i[k]` |
| `v2` | `0` | the `i[k]` joined by `s` |

where each `i[k]` is the decimal form, without leading zeros, of an integer with
`0 ≤ i[k] < m[k]`. These are the keys the Zarr v3 specification gives; a key under the array that
is not one of them (a chunk index outside the grid, `00`, a different separator) is one of
[§5](#5-other-objects)'s other objects.

### 3.2 Chunks

The **chunk objects** of a presented array are the store's objects whose keys are its chunk keys,
whatever their size. A chunk is **present** when its chunk object is not empty: its bytes are the
whole object, as the store holds it. A chunk without an object reads as the fill value, as in the
store. An empty chunk object is one of [§5](#5-other-objects)'s empty objects: its chunk is absent
too, and reads as the fill value, and, in a listed store, `refkv_source`'s member `empty` names it
([§5](#5-other-objects)). (zarr-python fails on an empty chunk object, which an interrupted write
can leave, rather than read the fill value; `empty` records that the object was there.)

**Sharded arrays.** An array whose codecs hold `sharding_indexed` has shards as its chunks: the
chunk grid's chunks are the shards, and each shard object is a chunk object, referenced whole,
with the codec and its index passing through. The output does not reference the inner chunks one
by one, so it is the same whatever a shard holds. The profile reads each shard's index
([§7.2](#72-reading)) only when the run is asked for its stored arrays in full, for the array's
stored description, whose units are then the inner chunks ([stored-arrays.md](stored-arrays.md); [spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)).
A reader that reads part of a shard
(its index, then an inner chunk) asks the reference store for ranges of the shard's entry, which
it reads as ranges of the shard's object, so partial reads stay exact. A shard of a sharded
array is the same reference as any chunk; VirtualiZarr's `ZarrParser` references shards whole
too.

<a id="type-zarr3object"></a>**`Zarr3Object`**, a present chunk, or an object under
`refkv_source/objects/` ([§5](#5-other-objects)): the whole of an object of the store, of size `z > 0`:

| part | range | presence | value |
|---|---|---|---|
| the object | a listed store's source range `(i, 0, z)`, `i` the object's own `url` source ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)); a zip file's `(0, ds, z)`, the entry's data in the zip file ([§7.4](#74-the-zip-form)) | required | every byte of the object |

### 3.3 Nodes that are not presented

A node below the root whose `zarr.json` fails [§2](#2-nodes) or [§3](#3-arrays), is not JSON
([spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents)), or is empty, is
**not presented**: it has no `zarr.json`, and its reason, the rule it failed first, is in the
root's source metadata ([`Zarr3Source`](#type-zarr3source)'s `not_presented`), in order of the
nodes' paths. In the zip form, an array a chunk of which is compressed is not presented either
([§7.4](#74-the-zip-form)). A node that is not presented is still a node of [§2](#2-nodes): a
candidate inside it is not a node (its node type may be unknown, so it is taken for an array),
and its ancestors are groups. Its document is read, but for one that is empty or, in the zip form,
compressed by a method other than deflate, which is an other object. Its objects are other objects, and they and its document are kept whole
([§5](#5-other-objects)), so the hierarchy keeps every byte of it.

A root that fails is the whole store, and the input is rejected, with its reason; a document of
any node past the caller's `json_bytes` or `json_depth` (2^24 bytes and 256 unless the caller sets
them, [spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)) is refused as past that budget,
naming it, as in `budget: zarr.json: JSON nests more than 256 deep (limit "json_depth")`: no node is
left out to stay within them.

<a id="type-zarr3notpresented"></a>**`Zarr3NotPresented`**, a node left out:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the node's path |
| `reason` | string | required | the rule it failed first |

## 4. Source metadata

The attributes of a Zarr v3 node are the target format's metadata already: OME-NGFF 0.5's `ome`,
xarray's and CF's attributes, GeoZarr's conventions. So they stay in place, beside the
declaration, as the HDF5 convention keeps an HDF5 object's
([hdf5 §2.1](../hdf5/spec.md#21-declaration-and-attributes)), departing from
[§8](#8-attributes) ("Nothing else"). Two attributes would collide
with the declaration, and **move** into the source metadata:

- `refkv_zarrified`, always: a store that is itself a refkv hierarchy nests its own record, as
  [§8](#8-attributes) says;
- `zarr_conventions`, unless it is a nonempty array of which no element is an object whose member
  `uuid` is `C`'s or whose member `name` is `"refkv_zarrified"`. Such an array lists other
  conventions' CMOs, which stay in place: on a node that declares the convention they follow `C`
  in its `zarr_conventions` ([§8](#8-attributes), "Other
  attributes"), and on any other node `zarr_conventions` is as written. Any other value (an
  object, an empty array, an array that names this convention or another refkv convention, whose
  member `refkv_zarrified` moves with it) moves, so that the output declares no convention whose
  member it does not hold.

A node's source metadata `S` ([§8](#8-attributes)) is the object of
these members, each present only when its value is not empty; the node has source metadata only
when `S` has a member:

<a id="type-zarr3source"></a>**`Zarr3Source`**, a node's `S`:

| member | type | presence | value |
|---|---|---|---|
| `attributes` | object | optional | the attributes moved, as written, in the document's order |
| `not_presented` | array of [`Zarr3NotPresented`](#type-zarr3notpresented) | optional | the root's, when a node is left out ([§3.3](#33-nodes-that-are-not-presented)), in order of their paths |

So a node's `zarr.json` is recovered from the output: its `attributes` are the output's, without
the declaration (and without `C` in `zarr_conventions`), with `S.attributes` set over them; its
other members are the output's; `consolidated_metadata` and the document's formatting (whitespace,
member order within nested objects, how a number that is not an integer is spelled) are in the
document, which is kept whole ([§5](#5-other-objects)). Members are copied as
[spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents) reads them, except that a number written
as an integer (a JSON number with no fraction and no exponent) is kept exactly, every digit,
beyond 2^53 − 1 too, as a `uint64` fill value of 18446744073709551615 needs; any other number is
its binary64 value.

Everything else the store holds is in its bytes, which the hierarchy references under
`refkv_source` ([§5](#5-other-objects), [§11](#11-the-sources-bytes)).

## 5. Other objects

An **other object** is an object of a listed store
([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) whose size is not 0 and which is neither
a node's `zarr.json` read ([§2](#2-nodes)) nor a chunk object of a presented array
([§3.2](#32-chunks)). Among them are READMEs, a Zarr v2 document (`.zgroup`, `.zarray`) beside
the hierarchy, the `zarr.json` of a candidate that is not a node, the objects under an array that
are not chunk keys, and all the objects of a node that is not presented
([§3.3](#33-nodes-that-are-not-presented)) but for its document. Every object of a listed store
whose size is not 0 and that is not a present chunk's object, each other object and each node's
`zarr.json` read, is kept whole: the hierarchy has the key `refkv_source/objects/<k>`, `k` the
object's key escaped as [§11](#11-the-sources-bytes) says (a last
segment `zarr.json`, `.zarray` or `.zgroup`, followed by any number of `~`, gets one `~` more), and
its bytes are the object's. A zip file has no objects in the hierarchy: `refkv_source/file`
references the zip file whole, every object's bytes included
([§11](#11-the-sources-bytes)).

**Empty objects and ignored keys** are as in [the Zarr v2 convention §5](../zarr2/spec.md#5-other-objects):
a listed store's empty objects have no entry, and their keys are `refkv_source`'s member `empty`
(a zip file's are in its bytes); the ignored keys, a listing's
([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) or a zip file's
([§7.4](#74-the-zip-form)), are `refkv_source`'s member `ignored`.

**The group `refkv_source`** is as in [the Zarr v2 convention §5](../zarr2/spec.md#5-other-objects): when
its source metadata has a member, a child of the root that declares the convention with the source
metadata [`Zarr3Listing`](#type-zarr3listing). A hierarchy that
has a node, an implicit group included, at the path `refkv_source` or below it is rejected (`the
node <p> is where the store's source metadata goes (refkv_source/)`, `<p>` the first such path).
When the root is an array, the keys under `refkv_source/` are plain keys of the archive.

<a id="type-zarr3listing"></a>**`Zarr3Listing`**, `refkv_source`'s source metadata:

| member | type | presence | value |
|---|---|---|---|
| `empty` | array of string | optional | a listed store's: the keys of the empty objects in ascending order of their UTF-8 bytes; present only when there is at least one |
| `ignored` | array of string | optional | the ignored keys in ascending order of their UTF-8 bytes; present only when there is at least one |

## 6. Example

The array `a` of the store `https://example.org/h.zarr/`, whose `zarr.json` is

```json
{
  "shape": [4, 6],
  "data_type": "int16",
  "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [2, 3]}},
  "chunk_key_encoding": {"name": "default", "configuration": {"separator": "/"}},
  "fill_value": -1,
  "codecs": [{"name": "bytes", "configuration": {"endian": "little"}}, {"name": "zstd", "configuration": {"level": 0, "checksum": false}}],
  "attributes": {"units": "m", "zarr_conventions": [{"uuid": "f17cb550-5864-4468-aeb7-f3180cfb622f", "name": "proj:"}], "refkv_zarrified": {"profile": "tiff"}},
  "dimension_names": ["y", "x"],
  "zarr_format": 3,
  "node_type": "array",
  "storage_transformers": []
}
```

has, in the output, the `zarr.json`

```json
{
  "shape": [4, 6],
  "data_type": "int16",
  "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [2, 3]}},
  "chunk_key_encoding": {"name": "default", "configuration": {"separator": "/"}},
  "fill_value": -1,
  "codecs": [{"name": "bytes", "configuration": {"endian": "little"}}, {"name": "zstd", "configuration": {"level": 0, "checksum": false}}],
  "attributes": {
    "units": "m",
    "zarr_conventions": [
      {
        "uuid": "95203d0a-6586-426a-b920-3db2f4f1e97e",
        "schema_url": "https://d-v-b.github.io/refkv/conventions/zarr3/schema.json",
        "spec_url": "https://d-v-b.github.io/refkv/conventions/zarr3/",
        "name": "refkv_zarrified",
        "description": "The Zarr layout of a Zarr v3 source zarrified by refkv, and the source's metadata"
      },
      {"uuid": "f17cb550-5864-4468-aeb7-f3180cfb622f", "name": "proj:"}
    ],
    "refkv_zarrified": {"zarr3": {"attributes": {"refkv_zarrified": {"profile": "tiff"}}}}
  },
  "dimension_names": ["y", "x"],
  "zarr_format": 3,
  "node_type": "array",
  "storage_transformers": []
}
```

and its present chunks `a/c/0/0`, `a/c/0/1` and `a/c/1/0` are entries referencing the objects of
those keys whole. An array of the same store without moved attributes has its `zarr.json` as
written.

## What the layout does not express

This section is informative.

- **Inner chunks of a shard** are not entries: a shard is one reference ([§3.2](#32-chunks)). A
  reader that does not know `sharding_indexed` reads neither the store nor the output.
- **Consolidated metadata** is only in the source's bytes ([§2](#2-nodes)); a reader that opens the
  output with consolidated metadata required finds none.
- **Implicit groups**: the output gives them a `zarr.json` the store does not have
  ([§2](#2-nodes)); only the source's bytes tell them apart.
- **Codecs are not checked** ([§3](#3-arrays)): an archive may name a codec no reader has, as its
  store does.
- **Compressed zip entries**: an array whose chunks are compressed in the zip file is left out
  ([§7.4](#74-the-zip-form)); its bytes are in the zip file, which `refkv_source/file` references.

# Part 2. The profile

The Zarr v3 profile of [spec/zarrify.md](../../spec/zarrify.md) is [§7](#7-zarr-v3-profile) of this
document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 7. Zarr v3 profile

A Zarr v3 store is read in one of two forms:

| form | input | `U` | its objects |
|---|---|---|---|
| **listed** | a store input ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)): a store URL, or a local directory with the URL it is served from or its own `file:` URL | the store URL, ending in `/` | the listing's ([spec/zarrify.md §1.5](../../spec/zarrify.md#15-listing-a-store)) |
| **zipped** | a file input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)) | the zip file's URL | its entries ([§7.4](#74-the-zip-form)) |

The two forms give the same hierarchy for the same store, but for `source.url`, the chunks'
sources, the entries under `refkv_source` (a store's objects, or the zip file,
[§5](#5-other-objects)), and the nodes only a zip file leaves out: an array with a compressed chunk,
and a node whose `zarr.json` is compressed with a method other than deflate
([§7.4](#74-the-zip-form)). Every other document is the same, and every chunk holds the same
bytes.

**Numbers.** The documents' integer literals are kept exactly where the convention copies them
([its §4](#4-source-metadata)), beyond 2^53 − 1 too, in place of
[§1.6](../../spec/zarrify.md#16-json-documents)'s last paragraph; every number the convention uses (a
size, a chunk shape) is its binary64 value, as [§1.6](../../spec/zarrify.md#16-json-documents) says.

### 7.1 Choosing the profile

**Listed form.** [spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)'s table of root keys
chooses it by a root key `zarr.json`, after the rows of the other profiles' root keys. A store
whose root has `.zarray` or `.zgroup` as well is read as Zarr v2, whose convention keeps the
`zarr.json` as an other object ([zarr2.md §5](../zarr2/spec.md#5-other-objects)), as it did before this
profile; zarr-python 3 would open such a store as Zarr v3, and a store that holds both versions
is left to the version its existing profile reads. Every host chooses by one rule of the Rust core
(`refkv_core::host::choose_profile`), from the registry's `store_run.root_keys`.

**Zipped form.** The **signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the
precedence of [formats/zarr3/profile.json](../../formats/zarr3/profile.json), after NumPy's `.npz` and before SAFE's
zip form): bytes 0–3 of `H` are `50 4B 03 04`, a ZIP local file header, and its name (bytes from
30, of the length in bytes 26–27, as far as `H` holds them) does not start with a segment ending
in `.SAFE` followed by `/`. So a zip file is a SAFE product's when its first entry is under a
`.SAFE` directory ([safe.md §8.1](../safe/spec.md#81-choosing-the-profile)), and this profile's otherwise.
zarr-python's `ZipStore` writes the root's `zarr.json` first; a zip file of a directory store
made with `zip -r` names its entries under the store's directory, which this profile reads as a
store whose root has no `zarr.json`, and rejects.

### 7.2 Reading

**Listed form.** The store is listed ([§1.5](../../spec/zarrify.md#15-listing-a-store)), then every
candidate's `zarr.json` ([§2](#2-nodes)) that is neither empty nor larger than
[§1.6](../../spec/zarrify.md#16-json-documents) allows is read whole, in one round, concurrently, each once; then the documents are checked from
the root down. So a document that cannot be read is a failure even when another document read in
the same round would reject the input. The `zarr.json` of a candidate below an array is read
with the others, since which candidates are arrays is known only once they are read; it is then an
other object. Then, where the run is asked for its stored arrays in full
([stored-array.md §6](../../spec/stored-array.md#6-in-the-ir), **In full**), in a second round,
the index of each shard of an array whose units may be its inner chunks
([stored-arrays.md](stored-arrays.md)) is read: a range of its object, once each. No other object
is read.

### 7.3 Chunks and other objects

Every chunk that the convention says is present ([§3.2](#32-chunks)) is an entry under its own
key, referencing the whole chunk object: in the listed form through its own `url` source
([§1.4](../../spec/zarrify.md#14-store-inputs)), in the zipped form as the range of the zip file its
entry's data is ([§7.4](#74-the-zip-form)). A chunk object of size 0 has no entry.

In the listed form every other object and every node's `zarr.json` of [§5](#5-other-objects) is
referenced whole in the same way, by an entry under the key `refkv_source/objects/<k>`, as
[the Zarr v2 profile](../zarr2/spec.md#72-chunks-and-other-objects) does; the sources are in ascending
order of their entries' keys. In the zipped form `refkv_source/file` references the zip file whole,
and the root's `source` gives its `size` ([the convention §11](#11-the-sources-bytes)).
The keys of the empty objects (listed) and the ignored keys are the members `empty` and `ignored`
of `refkv_source`'s source metadata ([§5](#5-other-objects)). `refkv_source/zarr.json` is, like
the chunks, not among the documents a reader fetches when it opens the archive
([the convention §8](#8-attributes)).

### 7.4 The zip form

The file is a ZIP archive (PKWARE APPNOTE 6.3), read from its end as
[the SAFE profile's zip form](../safe/spec.md#84-the-zip-form) reads one: its **end of central
directory**, ZIP64 records and **central directory** by the same rules, with the same messages.
Then:

- **Names.** An entry's name is a key. A key that
  [spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs) ignores (empty, ending in `/`, with an
  empty, `.` or `..` segment) is an **ignored entry**, recorded as [§1.4](../../spec/zarrify.md#14-store-inputs) records a listed key, with
  the entry's size `us` as its size: a directory entry of size 0 is not recorded. (Unlike SAFE,
  the store's root is the zip file's root, not a directory in it.)
- **Superseded entries.** When several entries have one name, the last in the central directory
  is the object, and the others are **superseded**: they are not read. zarr-python's `ZipStore` rewrites a document by adding an entry of the same
  name, and reads the last, as Python's `zipfile` does.
- **The store's objects** are the other entries, the last of each name, with size `us`. The
  candidates and the nodes are theirs, as in [§2](#2-nodes); a zip file whose root has no
  `zarr.json` is rejected (`not a Zarr v3 store: the root has no zarr.json`).
- **Local headers.** For each object of size `us > 0`, the 30 bytes at its local header offset
  `lho` are read as [the SAFE profile's](../safe/spec.md#84-the-zip-form) are: they MUST be a local file
  header, its data starts at `ds = lho + 30 + nn + ne` from the local header's own lengths, `ds + cs`
  MUST be at most the central directory's offset, and the objects' ranges `[lho, ds + cs)` MUST NOT
  overlap.
- **Methods.** An object with method 0 (stored) MUST have `cs = us` (`the stored zip entry <k>
  has a compressed size other than its size`); its bytes are `[ds, ds + us)` of the file. An object
  of another method is not read and is not checked, but:
  - a node's `zarr.json` with method 8 (deflate), whose `cs` and `us` are each at most
    [§1.6](../../spec/zarrify.md#16-json-documents)'s limit, is read whole and inflated: the raw deflate
    stream MUST end exactly at `cs` bytes and give exactly `us` bytes, whose CRC-32 MUST be the
    entry's, or the document cannot be read. The `us` of all of them together MUST be at most
    the budget `zarr3.max_inflated`, 2^27 unless the caller raises it
    ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)), checked before any is read, or the input is
    refused naming it and the limit in force (`budget: the deflated documents are larger than
    134217728 bytes together (limit "zarr3.max_inflated")` at the default);
  - a node's `zarr.json` of any other method cannot be read (`zarr.json: the zip entry has the
    compression method <m>`, the path before `zarr.json`): the node is not presented
    ([§3.3](#33-nodes-that-are-not-presented)), and the root rejects the input;
  - a chunk object of a presented array that is not stored and not empty means its array is not
    presented (`<p>: chunk <k> is compressed in the zip file (method <m>)`, the first such key),
    checked after the convention's rules; the root's rejects the input. (A chunk can be
    referenced in place only when it is stored. zarr-python's `ZipStore` stores every entry, and
    VirtualiZarr's `ZippedZarrParser` rejects a zip file with any compressed entry.)

The profile reads, in rounds: the file's last `min(size, 65557)` bytes; the ZIP64 locator and
record, when there are; the central directory; every object's local header; then the candidates'
documents; then, asked for its stored arrays in full, the index of each stored shard of an
array whose units may be its inner chunks ([stored-arrays.md](stored-arrays.md)), a range of its
data. It reads no other part of a chunk. Each local header is a
read of 30 bytes, which the read planner merges where they are close; a zip file of many large
chunks costs a request per chunk here. (VirtualiZarr presumes that a local header's lengths are
the central directory's, and reads none when the entries are then contiguous; this profile reads
them, so that a reference never rests on a presumption.)

### 7.5 Rejection

The input is rejected when a rule of [§1.4](../../spec/zarrify.md#14-store-inputs)–[§1.6](../../spec/zarrify.md#16-json-documents)
(listed form) or [§1.2](../../spec/zarrify.md#12-input) and [§7.4](#74-the-zip-form) (zipped form) fails,
and when the convention gives it no layout: wherever it says that the input is rejected, or that
something MUST hold and it does not. A node below the root that fails its rules is left out
instead ([the convention §3.3](#33-nodes-that-are-not-presented)). The rejection messages of the
roles are the source model's, [schema.json](../../rust/refkv-core/src/formats/zarr3/schema.json).

### 7.6 The description

This section is not part of the convention: nothing it specifies is written in an output. The
parser returns, beside the IR, a **description** of the store, listed or zipped: what it found of
the source, for a projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)), which give each array's chunks. It
holds none of an output's decisions: which nodes are presented and why
the others are not ([the convention §3.3](#33-nodes-that-are-not-presented)), an array the zip
file compresses a chunk of ([§7.4](#74-the-zip-form)), and what the hierarchy writes of each node
(the attributes moved into the source metadata, [§4](#4-source-metadata)) are the projection's,
which makes them from the description, and rejects the input where [§7.5](#75-rejection) says. It
is a JSON object with these members:

| member | value |
|---|---|
| `form` | `store` (listed) or `zip` |
| `profile` | `zarr3` |
| `candidates` | each candidate ([the convention §2](#2-nodes)), the root first, then by depth and path: `path`, and one of `json`, its `zarr.json` as parsed, as text (its integers and strings as written, its members in order, a repeated key kept); `error`, why it does not parse; or `unread`, why it was not read (empty, or, zipped, of a compression method the profile does not read; a document past `json_bytes` refuses the store, naming it) |
| `documents` | the keys of the documents the IR holds ([Zarr v3's source model](source-model.md#a-listed-store)): those read, of the candidates that are not below an array or a node left out ([the convention §2](#2-nodes)), in the order of their paths; none where the root's was not read, does not parse, or fails the checks of its document ([the convention §2](#2-nodes), [§3](#3-arrays)) but the 32 sizes of `shape`, which bound only the arrays presented: the documents are held whatever an array's axes |
| `ignored` | the keys the listing, or the zip file's names, ignored ([the convention §5](#5-other-objects)); listed, where there are any |

and, zipped, these:

| member | value |
|---|---|
| `objects` | each object the zip file stores (method 0) but the documents held: `[key, offset, length]`, its data's offset in the file and its length |
| `compressed` | each object of a length the zip file compresses: `[key, method]` |
| `counts` | `entries`, the zip file's entries; `objects`, the store's objects; `superseded`, the entries a later one of the same name supersedes; `emptyObjects`, the objects of no bytes |

Which candidates are nodes follows from their documents, and which documents the IR holds from
that, so the parser checks the candidates' documents as the projection does. It does not know
where an output keeps its source metadata: a store with a node at `refkv_source`
([the convention §5](#5-other-objects)) is parsed, and the projection rejects it.

### 7.7 Summary

This section is informative. Both implementations print a one-line JSON summary, with these
members:

| member | value |
|---|---|
| `groups` | the groups, implicit or not |
| `arrays` | the arrays presented |
| `shardedArrays` | the arrays presented with the codec `sharding_indexed` |
| `notPresented` | the nodes left out, when there are any |
| `chunks` | the number of chunk entries |
| `emptyChunks` | the chunk objects of size 0 |
| `objects` | the store's objects |
| `otherObjects` | the listed form's other objects ([§5](#5-other-objects)) |
| `form`, `entries`, `superseded`, `emptyObjects` | the zipped form's: `"zip"`, the zip file's entries, the superseded ones, and the objects of size 0 |
| `listingRequests` | the listed form's listing requests |
| `reads` or `planner` | the Rust core's counts: the object reads, or the file run's requests |
| `elements` | the Rust core's count: the IR's elements |

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 8. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares this
convention, in an output refkv's profiles write. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below). A node
that declares it has, in its attributes, the members of a
<a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C, …]`, `C` the convention's CMO ([§1](#1-declaration)), followed by the CMOs the node keeps in place ([§4](#4-source-metadata)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on any other node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "zarr3", "version": N, "source": {"url": "<U>"}, "zarr3": S}
```

and on any other node `{"zarr3": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§4](#4-source-metadata) specifies, and
[§5](#5-other-objects) for `refkv_source`: what the store's documents and listing hold for that
node, copied as [§10](#10-source-metadata-as-json) says.

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"zarr3"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"zarr3"` | [`Zarr3Source`](#type-zarr3source) | optional | `S`, the root's source metadata; present only when `S` has at least one member |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"zarr3"` | [`Zarr3Source`](#type-zarr3source) or [`Zarr3Listing`](#type-zarr3listing) | required | `S`, the node's source metadata, which has at least one member: `refkv_source`'s is a `Zarr3Listing` |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the source: of the zip file in the zipped form, and of the store, ending in `/`, in the listed form |
| `size` | integer | optional | `Z`, the zip file's size in bytes, after `url`: present for a zip file, a file input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and for no listed store ([§11](#11-the-sources-bytes)) |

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
([§5](#5-other-objects)). OME-NGFF readers ignore it. Producers SHOULD store its documents so
that a reader fetches them only when it opens the node (refkv writes them with the chunks, not
with the documents read when an archive is opened). The node's `zarr.json` exists only when it has
source metadata (a store's `empty` and `ignored` keys, [§11](#11-the-sources-bytes)). The
references to the source's bytes are under it too, as keys that are not nodes
([§11](#11-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, the convention adds to a node's attributes only
members that the hierarchy's target formats define:

| member | defined by | on |
|---|---|---|
| `zarr_conventions` | [`Declaration`](#type-declaration) | nodes that declare the convention |

A source that is itself a refkv hierarchy nests its own record under the key, so it can neither
collide with nor masquerade as the target formats' metadata. The convention departs from refkv's
other conventions in one point: a node's attributes are the source's own, kept in place beside the
key, but for the two that would collide with the declaration, which move under it
([§4](#4-source-metadata)), as the HDF5 convention keeps an HDF5 object's
([hdf5 §2.1](../hdf5/spec.md#21-declaration-and-attributes)).

## 9. Arrays

Every array's `zarr.json` is the store's own ([§3](#3-arrays)): the convention gives no array
document of its own, and every codec, data type, fill value and chunk grid passes through. A
chunk whose data the store does not hold has no entry (it reads as the fill value). An implicit
group's `zarr.json` ([§2](#2-nodes)), and `refkv_source`'s, are a `GroupDocument`:

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `{}`, or the members the convention gives: a [`Declaration`](#type-declaration) when the group declares the convention ([§8](#8-attributes)) |

**Codec names.** Every codec refkv's conventions name is one that a reader of Zarr v3 finds by
its name: zarr-python's own (and its names for numcodecs' codecs), imagecodecs-zarr's, the
zarr-extensions registry's, or refkv's own, which are named `refkv.<codec>`. This convention names
no codec of its own: the codecs of the store's arrays pass through by any name
([§3](#3-arrays)), and this rule does not constrain them.

## 10. Source metadata as JSON

The convention's source metadata is copied from the store's JSON documents
([§4](#4-source-metadata)), and from its listing ([§5](#5-other-objects)), not translated from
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

## 11. The source's bytes

The convention's hierarchy references the bytes it was made from, under `refkv_source`, and
records nothing of how a producer read them: no structure of the source beyond what the
convention presents. A reader that wants a value the hierarchy does not present reads it from
those bytes, by the Zarr v3 specification (and, for a zip file, the ZIP format's). Which entries
hold them depends on the input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input),
[§1.4](../../spec/zarrify.md#14-store-inputs)):

- **A zip file**, the zipped form ([§7](#7-zarr-v3-profile)). The entry `refkv_source/file` is a
  reference whose single range is `(0, 0, Z)`, the whole file, `Z` its size, and the root's
  [`Source`](#type-source) has the member `size`, `Z`. There is no such entry when `Z` is 0.
- **A listed store.** Every object whose size `s` is not 0, and that no other entry of the
  hierarchy references whole (by a range of that object from 0, of `s` bytes, as a present
  chunk's entry does), is the entry `refkv_source/objects/<k>`, `k` its key escaped (below), a
  reference whose single range is the whole object. The keys of the objects of size 0 are the
  member `empty` of `refkv_source`'s source metadata ([§8](#8-attributes)), and the keys the
  listing ignores and records ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) its member
  `ignored`, each in ascending order of their UTF-8 bytes, and each present only when it is not
  empty. So every object of the store is referenced whole, in one range, by an entry, or named in
  `empty`, and the listing is recovered from the hierarchy.

A zip file is an archive of entries, and a file: its bytes are `refkv_source/file`, and the names
its listing ignores and records ([§7.4](#74-the-zip-form)) are `refkv_source`'s `ignored`, as a
store's are.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node ([§8](#8-attributes)), present when it has source metadata: at least its `empty` or `ignored` member |
| `refkv_source/file` | object | the reference `(0, 0, Z)` | a zip file's bytes, whole; present when `Z` is not 0 |
| `refkv_source/objects/<k>` | object | the reference `(i, 0, s)`, `i` the object's source | an object of a listed store that no other entry references whole, and whose size `s` is not 0 |

**Escaping.** A last segment that a Zarr reader would take for a node's document does not end a
key under `refkv_source/objects/`: when the last segment of `k` is `zarr.json`, `.zarray` or
`.zgroup` followed by any number (zero included) of `~`, one `~` is appended to it. So
`zarr.json` is kept at `refkv_source/objects/zarr.json~`, `a/.zgroup` at
`refkv_source/objects/a/.zgroup~`, and `zarr.json~` at `refkv_source/objects/zarr.json~~`. The
escape is one to one: a key whose last segment is one of these names followed by at least one
`~` is the object's key with one `~` removed, and every other key is the object's. No Zarr v3 or
Zarr v2 reader then opens a node under `refkv_source/objects/`, and none opens one at
`refkv_source/file`.

**Checking the source** (informative). The source an archive references may change after it is made:
a zip file re-published under one name, an object of a store replaced. The source table pins each of
these references' sources ([spec/refkv.md §5.1](../../spec/refkv.md#51-pins)): a file input's with its size,
and its strong ETag when every response gave the same one ([spec/zarrify.md
§1.2](../../spec/zarrify.md#12-input)); a store's objects with their sizes alone ([spec/zarrify.md
§1.4](../../spec/zarrify.md#14-store-inputs)). A reader that reads any range of a pinned source, a chunk's
or this entry's, fails rather than return the bytes of a source whose pin no longer holds; but a
size pin does not tell apart two objects of one size. **An object pinned by its size alone and
replaced by another of the same size is detected only in an archive made with checksums**
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), **Checksums**), which carries the CRC-32C of each
referenced range, `refkv_source/file`'s and each `refkv_source/objects/<k>`'s among them: reading
that entry whole checks the whole file, or object, against the bytes the archive was made from,
which a size pin does not, and which no ETag gives for a local file or for a server that sends none.
refkv's `refkv.build.read_source`, which re-parses a zip file for what the convention does not
present, compares the file's size with the one the root records. To detect such a replacement, make
the archive with checksums.

These entries are references, not nodes. A hierarchy whose root is an array has them, and
`refkv_source/zarr.json`, as plain keys of the archive. A node of the presented hierarchy at
`refkv_source` or below it rejects the input ([§5](#5-other-objects)).
