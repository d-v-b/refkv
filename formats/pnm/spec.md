# PNM

The Zarr layout of a binary PGM or PPM file (Netpbm's gray and color images, `.pgm`, `.ppm` and
`.pnm`), and the translation of its header into JSON. The rules this convention shares with refkv's
other conventions are stated in [Part 3](#part-3-the-conventions-general-rules), for it alone. How
refkv produces this layout as a reference store, and which files it accepts, is the PNM profile,
[Part 2](#part-2-the-profile) below. The formats are those of Netpbm's
[PGM](https://netpbm.sourceforge.net/doc/pgm.html) and
[PPM](https://netpbm.sourceforge.net/doc/ppm.html) documents, and of the
[PBM](https://netpbm.sourceforge.net/doc/pbm.html) one, which gives the comments of all three, cited here
as "the Netpbm documents".

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `727acd32-a74f-4178-bfe0-87d24c89f98a` ·
Schema: [schema.json](schema.json)

Changes: [changes/pnm/](changes/), one file per change.

Added 2026-12-02.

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

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`ImageGroup`](#type-imagegroup) | the root: the image ([§4](#4-the-image)) |
| `zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | `M`: one level, the array `0`, with `omero` as [§4.2](#42-channels) says |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"pnm"`, `version` the convention's version, `source.url` the file's URL and `source.size` its size ([§1](#1-declaration)) |
| `zarr.json#/attributes/refkv_zarrified/pnm` | attribute | [`PnmRoot`](#type-pnmroot) | the root's source metadata ([§5.1](#51-the-root)) |
| `0/zarr.json` | array | [`PnmArray`](#type-pnmarray) | the samples ([§4.1](#41-the-array)) |
| `0/c/<coords>` | chunk | [`PnmChunk`](#type-pnmchunk) | every chunk of the array ([§8.3](#83-chunks)) |
| `refkv_source/file` | object | the reference `(0, 0, Z)`, `Z` the file's size | [the source's entries](#table-source): the file's bytes, whole ([§14](#14-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<coords>` | the chunk's coordinates along the array's axes, in decimal, one key segment each, in the axes' order ([§4.1](#41-the-array)): `<y>/<x>` for a gray image, `<c>/<y>/<x>` for a color one |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source
metadata of [§5.1](#51-the-root) as the member `"pnm"`. Its CMO is:

```json
{
  "uuid": "727acd32-a74f-4178-bfe0-87d24c89f98a",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/pnm/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/pnm/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a PNM source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"727acd32-a74f-4178-bfe0-87d24c89f98a"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/pnm/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-pnm-v<N>/formats/pnm/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/pnm/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-pnm-v<N>/formats/pnm/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a PNM source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

There are no other members. The convention's version is in the URLs, and changes as
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**, says.

The array has no attributes.

## 2. The header

A PNM file is an image: a text **header**, then its **raster**. **Whitespace** is a space (`20`), TAB
(`09`), LF (`0A`), VT (`0B`), FF (`0C`) or CR (`0D`). The header is, in this order:

| part | bytes | what it holds |
|---|---|---|
| the **magic** | 2 | `P5`, a gray image (PGM), or `P6`, a color one (PPM) |
| the **width** | decimal digits | the pixels of a row |
| the **height** | decimal digits | the rows |
| the **maxval** | decimal digits | the sample that is white, or the brightest of its color |
| the **delimiter** | 1 | one byte of whitespace, after which the raster starts |

Between the magic and the width, the width and the height, and the height and the maxval there is at
least one byte of whitespace, with any more whitespace and any **comments** around it. A comment is a
`#` and the bytes after it up to, but not including, a LF or a CR; its **text** is those bytes after the
`#`. The digits may begin with zeros.

A comment's line end is whitespace as any other: a comment may start straight after the magic or a
number, whose end its line end then is, and one that starts straight after the maxval ends with the
delimiter. So the Netpbm documents say since June 2024, and libnetpbm (`pm_getc` in `fileio.c`) always
read it. Before then the documents had the line end in the comment, as Pillow does, which reads such a
file otherwise: `5#c` and a line end before `3` are the number 53 there.

After the delimiter no comment is read: a `#` there is the raster's first byte, and so is the LF of a
CR and LF.

The **raster** is `height` rows of `width` pixels, the top row first and each row from its left. A
pixel is its gray sample, or its red, green and blue ones, in that order. A sample is of the bytes
[§3](#3-data-types) gives its maxval, the most significant first.

## 3. Data types

| maxval | Zarr data type | bytes per sample `b` |
|---|---|---|
| 255 | `uint8` | 1 |
| 65535 | `uint16`, big-endian | 2 |

The profile rejects the others ([§8.2](#82-checks)).

## 4. The image

The hierarchy is one image at the root ([§11](#11-images)), without a name, with one array at path
`"0"`: the root `zarr.json` is `{"zarr_format": 3, "node_type": "group", "attributes": A}`, where
`A` has `ome` (`M`, below), `zarr_conventions` and `refkv_zarrified` ([§1](#1-declaration)). The
scale of every axis is 1, and none has a unit: a PNM file states no size of a pixel.

### 4.1 The array

**Axes.** `y` and `x` for a gray image; `c`, `y` and `x` for a color one, `c` its three samples. The
rows run along `y`, the top one at 0.

**Stored order.** The raster is the row-major array `V` of shape `[height, width]`, or `[height,
width, 3]` for a color image, whose axes are then `y`, `x` and `c`.

<a id="type-pnmarray"></a>**`PnmArray`**, the array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[height, width]`, or `[3, height, width]` for a color image |
| `data_type` | string | required | from [§3](#3-data-types) |
| `chunk_grid` | object | required | regular: `V` is cut as [§13](#13-source-values-as-arrays) cuts contiguous values, with elements of `b` bytes and the chunk limit `L = 2^20` bytes; the array's chunk shape is that chunk shape, each axis's size in the array's axis order |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

Its codecs, in this order:

| codec | when |
|---|---|
| `{"name": "transpose", "configuration": {"order": [1, 2, 0]}}` | a color image, whose raster has the samples last |
| `{"name": "bytes", "configuration": {"endian": "big"}}` | `uint16` |
| `{"name": "bytes"}` | `uint8` |

**Chunks:** every chunk is present. The chunk with the coordinate `q_a` along each axis `a` is the
chunk of `V` with the same coordinates along the same axes: the bytes that
[§13](#13-source-values-as-arrays) gives it, an edge chunk along the cut axis followed by zero bytes
up to the whole chunk ([`PnmChunk`](#type-pnmchunk)).

The array holds the samples as stored. They are not linear in light: the Netpbm documents give them
the transfer function of ITU-R BT.709, and say that writers also store them linear, or as sRGB, which
no field of the header tells apart. The layout applies none.

### 4.2 Channels

`M` has an `"omero"` member, an [`Omero`](#type-omero), `{"channels": [...]}`, whose channels are
[`OmeroChannel`](#type-omerochannel)s, each with the [`Window`](#type-window) `{"min": 0, "max": m,
"start": 0, "end": m}`, `m` the maxval:

| image | channels, `label` and `color` |
|---|---|
| gray | `("C0", "FFFFFF")` |
| color | `("R", "FF0000")`, `("G", "00FF00")` and `("B", "0000FF")` |

## 5. Source metadata

The root's source metadata `S` ([§9](#9-attributes)) is an object with the members of
[§5.1](#51-the-root), in that order, translated by [§12](#12-source-metadata-as-json). Everything the
file holds is in its bytes, which the hierarchy references at `refkv_source/file`
([§14](#14-the-sources-bytes)).

### 5.1 The root

<a id="type-pnmroot"></a>**`PnmRoot`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `magic` | string | required | `"P5"` or `"P6"` |
| `width` | [`Integer`](#type-integer) | required | the width |
| `height` | [`Integer`](#type-integer) | required | the height |
| `maxval` | [`Integer`](#type-integer) | required | the maxval |
| `comments` | array of [`Text`](#type-text) | required | each comment's text ([§2](#2-the-header)), in the file's order, as a text value; `[]` without any |

A comment's text keeps the spaces around it. What `PnmRoot` leaves out of the header is its
whitespace, the zeros before its numbers, and which number each comment comes before: the header's
bytes have them. The comments stay on the root, as its other values do, however long: they do not grow
with the data, and the header's limit bounds them ([§8.1](#81-the-header)).

## 6. Example

The fixture `formats/pnm/fixtures/pnm_comments.ppm`, served at `https://example.org/pnm_comments.ppm`,
begins with this header, whose first comment holds the byte `A8`, which is not UTF-8, as Adobe
Photoshop's own comment does; a CR ends its fourth:

```
P6
#File written by a program\xA8 4.0
# a µm scale
5 #
3
# ends in a CR\r# another # mark
255
```

Its root `zarr.json` has these attributes (the CMO elided):

```json
{
  "ome": {
    "version": "0.5",
    "multiscales": [{
      "axes": [{"name": "c", "type": "channel"}, {"name": "y", "type": "space"}, {"name": "x", "type": "space"}],
      "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [1, 1, 1]}]}]
    }],
    "omero": {"channels": [
      {"label": "R", "color": "FF0000", "active": true, "window": {"min": 0, "max": 255, "start": 0, "end": 255}},
      {"label": "G", "color": "00FF00", "active": true, "window": {"min": 0, "max": 255, "start": 0, "end": 255}},
      {"label": "B", "color": "0000FF", "active": true, "window": {"min": 0, "max": 255, "start": 0, "end": 255}}
    ]}
  },
  "zarr_conventions": [C],
  "refkv_zarrified": {
    "profile": "pnm",
    "version": 0,
    "source": {"url": "https://example.org/pnm_comments.ppm", "size": 136},
    "pnm": {
      "magic": "P6",
      "width": 5,
      "height": 3,
      "maxval": 255,
      "comments": [{"latin1": "File written by a program¨ 4.0"}, " a µm scale", "", " ends in a CR", " another # mark"]
    }
  }
}
```

Its array has the shape and chunk shape `[3, 3, 5]`, the codecs `transpose` and `bytes`, and its one
chunk `0/c/0/0/0` is the range `(91, 45)` of the file.

## 7. What the layout does not express

This section is informative.

- **Other maxvals**, from 1 to 65534: the raster is as those of [§3](#3-data-types) are, so the
  layout would hold it with the maxval's window alone changed. The profile does not read them yet.
- **Several images.** The Netpbm documents allow a file to hold one image after another. Each would
  be an image of its own; the profile reads a file of one.
- **The other formats**: plain (text) images, which no chunk can reference as binary, PBM's packed
  bits, and PAM.
- **The transfer function** of the samples ([§4.1](#41-the-array)).

# Part 2. The profile

The PNM profile of [spec/zarrify.md](../../spec/zarrify.md) is [§8](#8-pnm-profile) of this document.
What every profile's Part 2 shares is in [spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 8. PNM profile

### 8.1 The header

The input is a PNM file, which its **signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input),
tested at the precedence of [formats/pnm/profile.json](../../formats/pnm/profile.json), after the
longer signatures) chose: byte 0 of `H` is `P` (`50`), byte 1 a digit from `1` to `7`, and byte 2
whitespace or a `#`. The signature takes the Netpbm formats that the profile rejects too, so that each
is rejected with its reason.

**Reads.** The file's first `min(size, 65536)` bytes, then, while they do not hold the whole header
and do not reach the file's end, as many bytes again as are held, up to 2^20 bytes in all. Then, when
bytes follow the raster and the reads before do not hold them, the first `min(64, size − n − B)` bytes
after it ([§8.2](#82-checks)).

### 8.2 Checks

The input is rejected when one of these holds, checked in this order:

- **Signature.** It does not have the signature ([§8.1](#81-the-header)), which a file zarrified by the
  profile's name may not: `not a Netpbm file`.
- **Magic.** It is not `P5` or `P6`: `the Netpbm format <magic> is not supported: <why>`.
- **Header.** The header ([§2](#2-the-header)) is not as the first of these found from its start says:
  `not a PNM header: <problem>`, `<problem>` being
  - `the <width, height or maxval> is not a decimal number: the byte <xx> at <offset> follows
    "<digits>"`, `<digits>` the last 20 of those read;
  - `the file ends before its header does`;
  - `it does not end within the file's first 1048576 bytes`.

  A number above 2^64 − 1 is read as 2^64 − 1.
- **Dimensions.** The width, then the height, is 0: `the <width or height> is 0`.
- **Maxval.** It is not in the table of [§3](#3-data-types): `the maxval <maxval> is not 255 or 65535,
  the two the profile reads`.
- **Raster.** With `n` the header's length and `B = height × width × s × b` (2^128 − 1 where that is
  more), `s` a pixel's samples, `n + B` is more than 2^53 − 1 or than the file's size: `the <B>-byte
  raster at <n> is outside the <size>-byte file`.
- **Another image.** Of the first 64 bytes after the raster (or those there are), the ones after any
  whitespace begin with a Netpbm signature, as [§8.1](#81-the-header) says a file's do: `another image
  follows the first, at <its offset>: a file of several images is not supported`. The Netpbm documents
  allow no bytes between images, but Netpbm's programs skip whitespace there (`pm_nextimage` in
  `pmfileio.c`), as much of it as there is: an image after 62 bytes of it or more is not found.
  Any bytes after the raster but an image found so change nothing: the documents say that most tools
  ignore what follows the first image.

### 8.3 Chunks

Every chunk of the convention's array ([§4.1](#41-the-array)) is present, at `0/c/<coords>`, and is
referenced as [the convention §13](#13-source-values-as-arrays) references a chunk of contiguous
values of `V` at `n` (with the chunk limit 2^20 bytes): one range of source 0, followed for an edge
chunk by its zero padding. Where [the convention §13](#13-source-values-as-arrays) makes that padding a
literal range, it is instead the range `(1, 0, p)` of the output's **zero data source**
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), `p` the padding's bytes: the source holds as
many zero bytes as the most padding any reference of the output holds. Where that section copies the
chunk (when its reference, with the padding as a literal range, would not fit in a payload), the chunk
is copied, with its padding. The output's source table is source 0, followed by the zero data source
when a reference is padded; it has no other data source.

<a id="type-pnmchunk"></a>**`PnmChunk`**, the chunk of `V` that starts `o` bytes into the raster and
holds `l` of its bytes, padded with `p` zero bytes (by [the convention §13](#13-source-values-as-arrays),
for the chunk at `(i_0, …, i_{a−1}, q, 0, …, 0)`, `o` is the offset it gives the chunk's bytes,
`l = m × s_a` and `p = (c − m) × s_a`, which is 0 but for an edge chunk along the cut axis):

| part | range | presence | value |
|---|---|---|---|
| the samples | source range `(0, n + o, l)` | required | the chunk's bytes in the file |
| the padding | source range `(1, 0, p)` | optional | when `p > 0`: the first `p` bytes of the zero data source |

Where [the convention §13](#13-source-values-as-arrays) copies the chunk, it is instead `bytes`: the
`l` bytes and the `p` zero bytes.

The archive has no other entries than the root's and the array's `zarr.json`, the array's chunks, and
the reference to the file's bytes.

### 8.4 Summary

This section is informative. Both implementations print a one-line JSON summary, with these members:

| member | value |
|---|---|
| `magic` | `"P5"` or `"P6"` |
| `sizes` | each axis's size, by the axis's name |
| `dataType` | the array's data type |
| `maxval` | the maxval |
| `chunkShape` | the array's chunk shape, in its axis order |
| `chunks` | the number of the array's chunks |
| `comments` | the number of the header's comments |
| the run's counts | the other members the run gives (`requests`, ...) |

### 8.5 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the file: what it found of the header, in PNM's own terms,
for a projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). Its JSON Schema is
[pnm/description.json](description.json). It holds none of an output's decisions: the data type of a
maxval ([§3](#3-data-types)), the axes, the channels ([§4](#4-the-image)) and the chunks
([§8.3](#83-chunks)) are the projection's.

It is a JSON object with these members:

| member | value |
|---|---|
| `magic`, `width`, `height`, `maxval`, `comments` | as [`PnmRoot`](#type-pnmroot) gives them |
| `samples` | a pixel's samples: 1 for `P5`, 3 for `P6` |
| `item` | the bytes of a sample |
| `raster` | the raster's range: `offset`, `n`, and `bytes`, `B` ([§8.2](#82-checks)) |
| `elements` | the ids of its IR elements ([formats/pnm/source-model.md](source-model.md)) by name: `header` and `data` |

The array's stored description is keyed by `header`
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)).

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 9. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata: in this
convention, none does, since the array has no attributes ([§1](#1-declaration)). A node that declares
it has, in its attributes, the members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) | required | the property (below) |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "pnm", "version": N, "source": {"url": "<U>", "size": Z}, "pnm": S}
```

`N` is the convention's version, and `S` is the root's **source metadata**, an object whose content
[§5](#5-source-metadata) specifies: what the file's header holds, translated by
[§12](#12-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"pnm"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"pnm"` | [`PnmRoot`](#type-pnmroot) | required | `S`, the root's source metadata ([§5.1](#51-the-root)) |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the file |
| `size` | integer | required | `Z`, the file's size in bytes, after `url` ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§14](#14-the-sources-bytes)) |

There are no other members. The property holds no time and nothing about the program that made
the hierarchy, so that two conforming producers make equivalent hierarchies from the same source. A
separate convention records the program, on the root only: [spec/provenance.md](../../spec/provenance.md),
whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else; that layout is what a producer of the format
writes. A reader ignores the members it does not know, and the convention's JSON Schema accepts them
without checking them.

**The source metadata node.** The group `refkv_source`, a child of the root, would hold the source's
metadata that grows with the data and the source's values kept as arrays. This convention keeps
neither, so the node's `zarr.json`, which exists only when it has source metadata or arrays, does not
exist. The reference to the source's bytes is under it, as a key that is not a node
([§14](#14-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where the convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§11](#11-images)) | the image, the root |
| `zarr_conventions` | [`Declaration`](#type-declaration) | the root |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 10. Arrays

The array's `zarr.json` is the JSON object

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

with no other members, and the values [§4.1](#41-the-array) gives. Chunk keys are
`<array path>/c/<i0>/<i1>/...`. A chunk whose data the file does not contain has no entry (it reads as
the fill value): every chunk of this convention's array is present.

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, by the file's maxval ([§3](#3-data-types)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number | required | `0` |
| `codecs` | array of object | required | the codecs [§4.1](#41-the-array) gives, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

[`PnmArray`](#type-pnmarray) names the array's type after this one, by the members it gives; the
members it does not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that order. This convention's are
[§4.1](#41-the-array)'s: `y` and `x`, with `c` before them for a color image.

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its name.
This table lists them, one row per codec, by name:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `transpose` | zarr-python | zarr-python |  |

## 11. Images

The root is an image: a group whose `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M}}`, where `M` is the OME-NGFF 0.5
object below. The image's other attributes are those of [§9](#9-attributes) (the convention's
declaration and property), and no other member is allowed. `M` is:

```json
{
  "version": "0.5",
  "multiscales": [{
    "axes": [{"name": "y", "type": "space"}, ...],
    "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [...]}]}]
  }],
  "omero": {"channels": [...]}
}
```

Its types, from the group's document down:

<a id="type-imagegroup"></a>**`ImageGroup`**, the image's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `ome`, an [`OmeImage`](#type-omeimage), and the members of a [`Declaration`](#type-declaration) |

<a id="type-omeimage"></a>**`OmeImage`**, `M`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`Multiscale`](#type-multiscale) | required | one multiscale |
| `omero` | [`Omero`](#type-omero) | required | next to `multiscales` ([§4.2](#42-channels)) |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the array, in its order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | one level, the array `0` |

The multiscale has no `name`.

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"c"`, `"y"` or `"x"` (**Axes**, [§10](#10-arrays)) |
| `type` | string | required | `"channel"` for `c`, `"space"` for the others |

It has no `unit` ([§4](#4-the-image)).

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | `"0"` |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale) alone |

<a id="type-scale"></a>**`Scale`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"scale"` |
| `scale` | array of number | required | 1 for every axis |

<a id="type-omero"></a>**`Omero`**:

| member | type | presence | value |
|---|---|---|---|
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per sample of a pixel ([§4.2](#42-channels)) |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | required | the window of [§4.2](#42-channels) |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

## 12. Source metadata as JSON

[§5](#5-source-metadata) lists the header's values and how each becomes a member of `S`. Unless it says
otherwise:

- **Names.** A value's member is named as the Netpbm documents name the value, in lower case, and
  members appear in the order the section lists them. The order of an object's members is not
  significant: producers compare JSON values
  ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).
- **Values** become JSON by their kind, as the table says; this document names these types in its
  own tables:

  | kind of value | type | JSON |
  |---|---|---|
  | an integer | <a id="type-integer"></a>`Integer` | a JSON integer (decimal digits, without a fraction or an exponent) of its exact value, whatever its magnitude |
  | a text | <a id="type-text"></a>`Text` | a **text value**: a string, or the object `{"latin1": T}` (below) |
  | an array of values | `array of T` | an array, in order |

- **Text values.** If a text's bytes are valid UTF-8, the text value is the JSON string they
  encode. Otherwise it is the object `{"latin1": T}`, where `T` is the string in which each byte
  `b` is the code point U+00`bb` (ISO 8859-1, not windows-1252, which some decoders give for that
  label). The tag keeps two byte strings that would read alike apart (`C3 A9` is `"é"`, `E9` is
  `{"latin1": "é"}`), so the bytes can always be recovered.

Producers compare these as JSON values: numbers by their values (an integer exactly, every digit),
strings by their characters ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).

## 13. Source values as arrays

This convention keeps none of the source's values as arrays of the source metadata node. The raster
([§4.1](#41-the-array)) is cut as **contiguous values**, by the rule below, with the chunk limit 2^20
bytes.

<a id="type-contiguous"></a>**Contiguous values** (an array of shape `S`, of rank `r`, whose elements of `e` bytes the source
holds contiguously in row-major order) are cut so that no chunk holds more than the chunk limit and
none lies outside the array. With `s_j = e × S[j+1] × … × S[r−1]`, the bytes of one index along
axis `j`, and `L` the chunk limit, an axis `j` with `s_j ≤ L` and `n = S[j]` is cut into
`k = ceil(n / floor(L / s_j))` chunks, or rather, among the counts `q = k`, …, `min(2k, n)` (each
with chunks of `c = ceil(n / q)` indices and the edge padding `(ceil(n / c) × c − n) × s_j` bytes),
the first whose padding is at most 1024 bytes, or, if none is, the one with the least padding (the
first of equals), when that padding is at most 64512 bytes (2^16 − 2^10) and, times the number of
edge chunks (`S[0] × … × S[j−1]`), at most 2^20 bytes or 1/64 of the array's bytes
(`floor(e × S[0] × … × S[r−1] / 64)`), whichever is larger. The cut axis `a` is the first `j` with
`s_j ≤ L` (`e` is at most `L`) that some such count fits, or the last axis, with `k` chunks, if none
does. The chunk shape is 1 along the axes before `a`, `c` along `a` and `S[j]` along those after,
and the grid has `ceil(n / c)` chunks along `a`. The chunk at `(i_0, …, i_{a−1}, q, 0, …, 0)` is the
`m × s_a` bytes, `m = min(c, n − q × c)`, that start
`((… (i_0 × S[1] + i_1) × … ) × S[a−1] + i_{a−1}) × n × s_a + q × c × s_a` bytes into the values;
when `m < c` it is padded with `(c − m) × s_a` zero bytes, a literal of the reference when the
reference fits in a payload ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and otherwise the
chunk is copied with its padding. (A profile may name that literal's bytes as a range of its zero
data source instead, as [spec/zarrify.md §1.2](../../spec/zarrify.md#12-input) allows: the chunk is copied
all the same when the reference, with the literal, would not fit.) An array of rank 0 is one chunk;
an array with a size of 0 has no chunks, and the chunk shape `max(1, S[j])`.

What each chunk holds is these bytes. A producer references them in the source where it can, and
copies them where it must.

## 14. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by the Netpbm documents.
A PNM source is a file ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): the entry
`refkv_source/file` is a reference whose single range is `(0, 0, Z)`, the whole file, `Z` its size, and
the root's [`Source`](#type-source) has the member `size`, `Z`.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/file` | object | the reference `(0, 0, Z)` | the file's bytes, whole |

**Checking the source** (informative). The source an archive references may change after it is made:
a file re-published under one name. The source table pins the reference's source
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

These entries are references, not nodes. A node of the presented hierarchy at `refkv_source` or below
it would reject the input; this convention's nodes are the root and `0`, so none is there.
