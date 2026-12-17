# IMS

The Zarr layout of an Imaris file (`.ims`, HDF5), and the translation of
its HDF5 attributes into JSON. The rules every refkv convention may follow that this one follows
are stated for it in [Part 3](#part-3-the-conventions-general-rules). How
refkv produces this layout as a reference store, and the subset of HDF5 that
it reads, is the IMS profile, [Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `5067a535-8261-4b25-a93c-1985ed333bde` ·
Schema: [schema.json](schema.json)

Changes: [changes/ims/](changes/), one file per change.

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
   hierarchy references the source's bytes, whole ([§12](#12-the-sources-bytes)), so what the layout does not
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

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`ImageGroup`](#type-imagegroup) | the root: the image ([§4](#4-output)) |
| `zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | `M`: one level per resolution level `r`, the array `<r>`, with the name, scales and translation of [§4](#4-output), and `omero` as [§4](#4-output) says |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"ims"`, `version` the convention's version, `source.url` the file's URL and `source.size` its size; no member `"ims"`: the root has no source metadata of its own ([§1](#1-declaration)) |
| `<r>/zarr.json` | array | [`ImsArray`](#type-imsarray) | the pixels of level `r` ([§4](#4-output)) |
| `<r>/c/<coords>` | chunk | [`ImsChunk`](#type-imschunk) | an allocated chunk of a dataset `(r, t, c)` that is not wholly outside the image ([§4](#4-output), [§7.8](#78-chunk-references)); the others have no entry |
| `refkv_source/file` | object | the reference `(0, 0, Z)`, `Z` the file's size | [the source's entries](#table-source): the file's bytes, whole ([§5](#5-source-metadata)) |

| placeholder | value |
|---|---|
| `<r>` | the resolution level `r`, from 0 to `R − 1`, in decimal |
| `<coords>` | the chunk's coordinates along the array's axes, in decimal, one key segment each: `<t>/<c>/<i>/<j>/<k>`, each of `<t>`, `<c>` and `<i>` only for the axes present (so it stands for two to five segments): `t` the time point, `c` the channel, and `(i, j, k)` the chunk's grid coordinates in the dataset `(r, t, c)` |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)). It has no source
metadata of its own: the HDF5 file is in its bytes, which the hierarchy
references ([§5](#5-source-metadata)). Its CMO is:

```json
{
  "uuid": "5067a535-8261-4b25-a93c-1985ed333bde",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/ims/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/ims/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a IMS source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO, with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"5067a535-8261-4b25-a93c-1985ed333bde"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/ims/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-ims-v<N>/formats/ims/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/ims/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-ims-v<N>/formats/ims/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a IMS source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, and what the URLs of each name, are those of
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**.

## 2. The source

An Imaris file (`.ims`) is an HDF5 file holding a fixed layout of groups and
datasets ([§2.2](#22-the-imaris-layout)): one chunked 3-D dataset per resolution level, time point and
channel, with text attributes for the sizes and the metadata ([§3](#3-metadata)). The
zarrifier reads the HDF5 structure itself, by the subset of the HDF5 file
format (The HDF Group's *HDF5 File Format Specification*, version 3) that
[§7.1](#71-hdf5-structures)–[§7.6](#76-attributes) describe; whatever falls outside the subset rejects the input. The
image's pixels are never read.

The subset is what real Imaris files use. Files written by Imaris 7 to 9,
ImarisWriter and Andor Fusion have superblock version 2, version 2 object
headers, compact groups and, for groups of more than 8 links or attributes,
dense ones (a fractal heap and a version 2 B-tree), long attributes as huge
heap objects, and chunks indexed by version 1 B-trees, uncompressed or with
deflate. Imaris 5.5 files have version 1 object headers and symbol-table
groups. Imaris 10 makes the root group's `DataSet` and `DataSetInfo` soft
links to `/Workflows/InitialImages/...`. Files written with newer HDF5
format bounds (superblock version 3, layout versions 4 and 5) index chunks by
fixed arrays or as a single chunk, by extensible arrays or version 2
B-trees when dimensions are unlimited, and implicitly when chunks are
allocated early. Imaris 10 and ImarisWriter can also compress chunks with LZ4
(filter 32004), alone or after byte shuffling (filter 2).


### 2.1 Attributes as text

**Text.** Imaris writes each attribute as a 1-dimensional array of
1-character strings. An attribute read as **text** MUST have a string
datatype (class 3), of any size, padding and character set; any other
datatype rejects the input. Its text is its data up to the first NUL byte
(all of it if there is none), decoded as UTF-8 if it is valid UTF-8, and
otherwise byte by byte as the code points U+0000 to U+00FF (ISO 8859-1).
The kinds of text, each with leading and trailing whitespace
([spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic)) removed first:

| kind | the text |
|---|---|
| a **decimal** | matches `[+-]?([0-9]+(\.[0-9]*)?\|\.[0-9]+)([eE][+-]?[0-9]+)?` and its value ([spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic)) is finite. Any other text is not a decimal |
| a **list of `n` decimals** | split at each run of whitespace, has exactly `n` parts, each a decimal |
| an **integer** | is one or more digits |

### 2.2 The Imaris layout

Names below are ASCII; a number in a name is in decimal without leading
zeros. The zarrifier opens ([§7.3](#73-groups-and-links)) these groups, following each link ([§7.3](#73-groups-and-links))
to reach them:

- The root group. Without a link `DataSet`, the file is not an Imaris file
  and is rejected. That link leads to the group `DataSet`, which MUST have a
  link `ResolutionLevel 0` (else the file is not an Imaris file).
- **Levels:** `R` is the number of consecutive links `ResolutionLevel 0`,
  `ResolutionLevel 1`, ... of `DataSet`, which MUST be at most 64 (a link
  `ResolutionLevel 64` after 64 consecutive ones rejects the input): the budget
  `ims.max_levels`, which a caller raises
  ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)) (`budget: more than 64 resolution
  levels (limit "ims.max_levels")`).
- **Time points:** `T` is the number of consecutive links `TimePoint 0`,
  `TimePoint 1`, ... of the group `ResolutionLevel 0` (at least 1).
- **Channels:** `C` is the number of consecutive links `Channel 0`, ... of
  the group `ResolutionLevel 0/TimePoint 0` (at least 1), which MUST be at most 1024, the budget
  `ims.max_channels`, which a caller raises ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits))
  (`budget: more than 1024 channels (limit "ims.max_channels")`).
- `R × T × C` MUST be at most 100000, the budget `ims.max_datasets` (`budget: more than 100000
  datasets (limit "ims.max_datasets")`).
- For every level `r < R`, time point `t < T` and channel `c < C`, the
  link `ResolutionLevel r` of `DataSet`, `TimePoint t` of the group it
  leads to and `Channel c` of the group that leads to MUST exist; each group
  is opened. Other links of these groups (beyond `T` time points or `C`
  channels, `Histogram`, ...) are not followed. The channel group's
  attributes are read ([§7.6](#76-attributes)), and it MUST have a link `Data`, which leads to
  the **dataset** `(r, t, c)`, read by [§7.5](#75-datasets-and-chunks) with its allocated chunks.
  - The channel group's attributes `ImageSizeZ`, `ImageSizeY` and
    `ImageSizeX`, read as text, MUST be integers from 1 to 2^53 − 1: the
    image's size `(Z, Y, X)`. (Imaris pads the dataset to whole chunks; the
    image is its part from the origin.)
  - The dataset MUST have rank 3, its sizes (in order z, y, x) MUST be at
    least `Z`, `Y` and `X`, and its filters, in pipeline order, MUST be shuffle (2) if any,
    then deflate (1, whose chunks are zlib streams) or LZ4 (32004) if any, then Fletcher32 (3) if
    any. Others are rejected by an output ([§7.7](#77-rejection)).
  - Its **data type**, by its datatype. A fixed-point datatype of 1, 2 or 4 bytes MUST have the
    fields of the table's first two rows, and a floating-point datatype of 4 bytes those of its
    last row, else the input is rejected; any other datatype is rejected by an output
    ([§7.7](#77-rejection)).

    | class | size | its fields | data type |
    |---|---|---|---|
    | 0 (fixed-point) | 1, 2 or 4 | bit offset (2 bytes at property byte 0) 0 and precision (2 bytes at 2) 8 × the size; bit 3 (signed) of the bit fields clear | `uint8`, `uint16` or `uint32` |
    | 0 (fixed-point) | 1, 2 or 4 | as above, with bit 3 (signed) set | `int8`, `int16` or `int32` |
    | 1 (floating-point) | 4 | bit fields with bit 6 clear, bits 4–5 (mantissa normalization) equal to 2 and bits 8–15 (sign location) equal to 31; properties the bit offset 0 and precision 32 (2 bytes each), exponent location 23, exponent size 8, mantissa location 0 and mantissa size 23 (1 byte each), and exponent bias 127 (4 bytes) | `float32` |

    Bit 0 of the bit fields is the **byte order**: big-endian if set, else
    little-endian.

For an output ([§7.7](#77-rejection)), all datasets MUST have the same data type and, for data
types of 2 or 4 bytes, the same byte order, and all datasets of a level `r` MUST have the same
image size `(Zr, Yr, Xr)`, the same chunk shape `(cz, cy, cx)` and the same filters: a level's
are its first dataset's. Levels may differ in chunk shape and filters.

## 3. Metadata

If the root group has a link `DataSetInfo`, it is followed and the group
opened. Each of that group's links `Image`, `Channel c` (for `c < C`) and `TimeInfo` that
exists is followed, the group opened, and its
attributes read; a missing group has no attributes. These attributes are
read as text ([§7.6](#76-attributes)) where present:

| group | attribute | read as |
|---|---|---|
| `Image` | `ExtMin0`, `ExtMin1`, `ExtMin2`, `ExtMax0`, `ExtMax1`, `ExtMax2` | each a decimal, else absent |
| `Image` | `Unit`, `Name` | text |
| `Channel c` | `Name` | text |
| `Channel c` | `Color` | a list of 3 decimals, else absent |
| `Channel c` | `ColorRange` | a list of 2 decimals, else absent |
| `Channel c` | `ColorMode`, `ColorTableLength` | text, which never rejects the input: each is absent if its value cannot be read ([§7.6](#76-attributes)) or its datatype is not a string |
| `TimeInfo`, only if `T > 1` | `TimePoint1`, `TimePoint<T>` | text |

Other attributes, and the other groups (`Thumbnail`, `Scene`,
`DataSetTimes`, ...), are not read, except a channel's **color table**,
`ColorTable`, which is read only where [§4](#4-output) needs it (for the color) and
never rejects the input. It is text, or absent:

- If `Channel c` has an attribute `ColorTable`, it is that attribute read
  as text, or absent if its value cannot be read or its datatype is not a
  string, as above.
- Otherwise, if `Channel c` has a link `ColorTable` (Imaris writes a table
  too large for an attribute as a dataset of 1-character strings, one per
  row), the link is followed ([§7.3](#73-groups-and-links)) and the dataset it
  leads to is read as the source metadata reads one ([§7.5](#75-datasets-and-chunks), with
  [§7.9](#79-source-metadata-structures)'s datasets of every layout).
  Its data is the `n` bytes, for `n` the datatype's size times the product
  of the dataspace's sizes, that a compact dataset holds (exactly `n`
  bytes) or that start at a contiguous dataset's address (allocated, and
  lying within the file). The color table is the text of that data, by the
  rule for an attribute's text ([§2.1](#21-attributes-as-text)), if the datatype is a string (class
  3), the dataspace is not null, there are no filters and the layout is compact
  or contiguous, however long it is ([§4](#4-output) takes a color only from a table of at most
  2^18 bytes); the color tables read, of every channel, are at most 2^24 bytes in all, the budget
  `ims.max_color_tables`, which a caller raises, a dataset's counted by its data's `n` bytes, whatever
  its text, before they are read, and an attribute's by its text's bytes ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits))
  (`budget: the color tables are more than 16777216 bytes in all (limit "ims.max_color_tables")`).
  Otherwise (a chunked or
  filtered dataset, another datatype, an object that is not a dataset, or a
  structure that breaks a rule of [§7.1](#71-hdf5-structures)–[§7.6](#76-attributes) or [§7.9](#79-source-metadata-structures)) it is absent.
- Otherwise it is absent.

- **Extents.** For the axes `x`, `y` and `z` (`i` = 0, 1, 2): if
  `ExtMin<i>` and `ExtMax<i>` are both present, let
  `e = ExtMax<i> − ExtMin<i>`; if `e` is infinite an output rejects the input
  ([spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic), [§7.7](#77-rejection)), and if `e > 0` the axis has the **extent** `e`.
- **Unit.** If `Unit` is absent or empty, the unit is `micrometer`, Imaris's
  default. Otherwise it is the unit of `Unit` by
  [§11](#11-units) (matched exactly) if that is a length unit, and there is none if not.
- **Time step.** Imaris records the date and time of each time point, not a
  period. A time point's text is **valid** if it is exactly `YYYY-MM-DD
  hh:mm:ss`, optionally followed by `.` and one or more digits, with each
  letter a digit; with month `MM` from 1 to 12, day `DD` from 1 to the
  month's length (February has 29 days in years divisible by 4 but not by
  100, and in years divisible by 400), `hh` at most 23 and `mm` and `ss`
  at most 59. Its whole seconds are
  `I = 86400 d + 3600 hh + 60 mm + ss`, where `d` is the number of days
  from 1970-01-01 to its date in the proleptic Gregorian calendar (exact
  integers), and its fraction `F` is the decimal `0.` followed by its
  digits after the `.` (0 without them). If `T > 1` and `TimePoint1`
  (`I1`, `F1`) and `TimePoint<T>` (`IT`, `FT`) are both valid, let
  `Δ = D + (FT − F1)`, where `D = IT − I1` is the integer difference
  computed exactly and then converted to binary64, `FT` and `F1` are the
  fractions converted to binary64 ([spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic)), and the subtraction and addition
  are binary64 operations in that order. If
  `Δ > 0` the **time step** is `Δ / (T − 1)` seconds, the mean interval
  between time points. Otherwise there is no time step.

## 4. Output

One image at the archive root ([§10](#10-images)), with one array per level `r` at path
`"<r>"`.

**Axes:** `t` if `T > 1`; `c` if `C > 1`; `z` if level 0's `Z` is
more than 1 or some level's `cz` is more than 1 (a chunk of several z
planes keeps them, so that its bytes decode to its Zarr chunk); then `y`,
`x`. When level 0's `Z` is 1, every level's `Z` MUST be 1, else an output rejects the input
([§7.7](#77-rejection)).

<a id="type-imsarray"></a>**`ImsArray`**, the **array** of level `r`'s `zarr.json`
([§9](#9-arrays)): an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `dimension_names` | array of string | required | the axes (above) |
| `shape` | array of integer | required | `T`, `C`, `Zr`, `Yr`, `Xr`, each only for the axes present |
| `data_type` | string | required | the data type of [§2.2](#22-the-imaris-layout) |
| `chunk_grid` | object | required | regular, its chunk shape 1, 1, `cz`, `cy`, `cx`, each only for the axes present |
| `codecs` | array of object | required | `bytes` (with the byte order as its `endian` for data types of 2 or 4 bytes), followed in pipeline order by `{"name": "numcodecs.shuffle", "configuration": {"elementsize": s}}` for shuffle, `s` the data type's size, `numcodecs.zlib` for deflate and `imagecodecs_lz4h5` for LZ4. Fletcher32 has no codec: [§7.8](#78-chunk-references) leaves its checksum out |
| `attributes` | object | required | `{}` |

**Scale** of level `r`, for each axis:

| axis | scale | unit |
|---|---|---|
| a spatial axis with an extent `e` | `e / Nr`, where `Nr` is the level's size along it (`Xr`, `Yr` or `Zr`) | the unit ([§3](#3-metadata)) |
| a spatial axis without an extent | 1 | none |
| `t` | the time step, if there is one; else 1 | `second` with a time step; else none |
| `c` | 1 | none |

(Imaris's extents span the image at every level, so a level's voxel size is the extent
over its size.)

**Translation:** when every spatial axis present has an extent, every level
has the translation ([§10](#10-images)) `ExtMin0` for `x`, `ExtMin1` for
`y`, `ExtMin2` for `z` and 0 for `t` and `c`: Imaris's extents are
the outer corners of the image. Otherwise there is none.

**Name:** `Name` of `Image`, if present, not empty and at most 256 bytes
long in UTF-8.

**omero:** when `C` is at most 64, `M` has `"omero"`, an
[`Omero`](#type-omero) with one
[`OmeroChannel`](#type-omerochannel) per channel `c` (even when there is no
`c` axis). With more channels `M` has no `"omero"` member, so that the root does not grow
with `C` (the channels' metadata is kept in the source metadata, [§5](#5-source-metadata)).
Channel `c`'s members:

| member | value |
|---|---|
| `label` | the channel's `Name` if present, not empty and at most 256 bytes long in UTF-8, else `Channel <c>` |
| `color` | the color (below) |
| `active` | `true` |
| `window` | the window (below); absent when the window table gives none |

The color: Imaris colors a channel either by a base color, `Color`, or
by a lookup table, `ColorTable`, which maps the bottom of the channel's
display range to its first entry and the top to its last; `ColorMode`
says which (`BaseColor` or `TableColor`). Three decimals `v` (red,
green, blue), each from 0 to 1, give the six uppercase hexadecimal
digits of `floor(v × 255 + 0.5)` for each in turn.

| color | its three values | when |
|---|---|---|
| the **base color** | `Color`'s three values | `Color` is present and they are each from 0 to 1 |
| the **table color** | the last three values of the color table ([§3](#3-metadata); the table's top entry) | `ColorTableLength` is an integer `L` from 1 to 2^53 − 1, the color table is a list of `3 × L` decimals, and those three values are each from 0 to 1; a table read from a dataset of more than 2^18 bytes has none |

The channel's color is the first that exists, in this order:

| `ColorMode`, with leading and trailing whitespace removed | color |
|---|---|
| `TableColor` | the table color, else the base color, else `FFFFFF` |
| anything else, or absent | the base color, else the table color, else `FFFFFF` |

A table that is malformed in any way (a missing or
non-integer length, a different number of values, a value that is not
a decimal or out of range) has no table color; it never rejects the
input. (The color table need not be read when the base color is
chosen first and exists, or when `ColorTableLength` is not such an
integer: the color is the same.)

The window, a [`Window`](#type-window), where `lo` and `hi` are the smallest
and largest values of the data type (0 and 2^n − 1 unsigned, −2^(n−1) and 2^(n−1) − 1
signed, for `n` bits), and `s`, `e` the two values of `ColorRange`:

| data type | `ColorRange` | window |
|---|---|---|
| an integer data type | present | `{"min": lo, "max": hi, "start": s, "end": e}` |
| an integer data type | absent | `{"min": lo, "max": hi, "start": lo, "end": hi}` |
| `float32` | present | `{"min": s, "max": e, "start": s, "end": e}` |
| `float32` | absent | none |

**Chunks:** the chunk of level `r` with coords `t`, `c`, `i` (each only
when its axis is present), `j`, `k` is the chunk at grid coordinates
`(i, j, k)` of dataset `(r, t, c)`, as HDF5 stores it (zlib-compressed
for deflate), without a Fletcher32 checksum: an [`ImsChunk`](#type-imschunk). It is present when that chunk is allocated
and not wholly outside the image (`i × cz < Zr`, `j × cy < Yr` and `k × cx < Xr`);
otherwise it is absent (the fill value, 0). HDF5 stores edge chunks
whole, like Zarr, so a chunk's bytes decode to its Zarr chunk.

## 5. Source metadata

An Imaris file is an HDF5 file, and the image ([§4](#4-output)) is only part of it. The
rest (the attributes of every group, which hold the extents, units,
channels, acquisition settings and time points; the histograms; the
thumbnail; `DataSetTimes`; the objects of `Scene` and `Scene8`; and
whatever else a writer adds) is in the file's bytes, which the hierarchy references at
`refkv_source/file` ([§12](#12-the-sources-bytes)).

## 6. Example

The root of a file at `https://example.org/a.ims`:

```json
"refkv_zarrified": {
  "profile": "ims",
  "version": 0,
  "source": {
    "url": "https://example.org/a.ims"
  }
}
```

# Part 2. The profile

The IMS profile of [spec/zarrify.md](../../spec/zarrify.md) is [§7](#7-ims-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 7. IMS profile

**Choosing the profile** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): the profile has no
signature of its own. A file with the HDF5 signature is the HDF5 profile's, which chooses this
one for an Imaris file ([hdf5.md §8.1](../hdf5/spec.md#81-choosing-the-profile): a root link `DataSet`
to a group with a link `ResolutionLevel 0`); this profile then reads the file from its first
bytes. An HDF5 file named as this profile's input that is not an Imaris file is rejected by
this profile.

An Imaris file (`.ims`) is an HDF5 file holding a fixed layout of groups and
datasets ([the convention §2.2](#22-the-imaris-layout)): one chunked 3-D dataset per resolution level, time point and
channel, with text attributes for the sizes and the metadata ([the convention §3](#3-metadata)). The
zarrifier reads the HDF5 structure itself, by the subset of the HDF5 file
format (The HDF Group's *HDF5 File Format Specification*, version 3) that
[§7.1](#71-hdf5-structures)–[§7.6](#76-attributes) describe; whatever falls outside the subset rejects the input. The
pixels are never read.

The subset is what real Imaris files use. Files written by Imaris 7 to 9,
ImarisWriter and Andor Fusion have superblock version 2, version 2 object
headers, compact groups and, for groups of more than 8 links or attributes,
dense ones (a fractal heap and a version 2 B-tree), long attributes as huge
heap objects, and chunks indexed by version 1 B-trees, uncompressed or with
deflate. Imaris 5.5 files have version 1 object headers and symbol-table
groups. Imaris 10 makes the root group's `DataSet` and `DataSetInfo` soft
links to `/Workflows/InitialImages/...`. Files written with newer HDF5
format bounds (superblock version 3, layout versions 4 and 5) index chunks by
fixed arrays or as a single chunk, by extensible arrays or version 2
B-trees when dimensions are unlimited, and implicitly when chunks are
allocated early. Imaris 10 can also compress chunks with LZ4
(filter 32004), alone or after byte shuffling (filter 2); no codec of [§9](#9-arrays)
decodes those, so such files are rejected.

### 7.1 HDF5 structures

- **Fields.** Every integer in an HDF5 structure is unsigned and
  little-endian. Addresses and lengths are 8 bytes (the superblock below
  requires it). An address with all 64 bits set is **undefined**; any other
  address, and every field this section calls a length, MUST be at most
  2^53 − 1. Where this section reads `n` bytes at an
  address `a`, they MUST lie within the file; where it reads a field at an
  offset of a structure (a message, a node, a record), the field MUST lie
  within the structure. Otherwise the input is rejected.
- **Not read:** checksums, reserved bytes, timestamps, and every field this
  section does not name. A structure's version or signature is checked only
  where this section says so.

**Superblock.** The file starts with the HDF5 signature `89 48 44 46 0D 0A
1A 0A`, or has it after a user block ([hdf5.md §8.2](../hdf5/spec.md#82-reading)), whose size every address
below is then relative to; byte 8 is the superblock version. By the version, the bytes read and
the fields' offsets in them:

| version | bytes read | size of addresses, of lengths | base address (8 bytes) | root group's object header address (8 bytes) |
|---|---|---|---|---|
| 0 | the first 72 | bytes 13 and 14 | at 24 | at 64, in the root group's symbol table entry |
| 1 | the first 76 | bytes 13 and 14 | at 28 | at 68, in the root group's symbol table entry |
| 2 or 3 | the first 48 | bytes 9 and 10 | at 12 | at 36; the superblock extension is not read |

Any other version rejects the input.

Both sizes MUST be 8, the base address MUST be the superblock's offset in the file, and the root
group's address MUST be defined.

### 7.2 Object headers

An object header at address `a` is a list of **blocks** that hold its
messages.

- **Version 2**, if the 4 bytes at `a` are `OHDR`: byte `a + 4` MUST be
  2 and byte `a + 5` holds flags `F`. Starting at byte `a + 6` come 16 bytes if
  `F & 0x20`, then 4 bytes if `F & 0x10`, then the length `s` of the first
  block in `2^(F & 3)` bytes. The first block is the `s` bytes after that
  length; it and the 4 bytes after it (a checksum) MUST lie within the file. A
  message starts with a header of 4 bytes, or 6 if `F & 4`: the type (1
  byte), the size of its data (2 bytes), its flags (1 byte) and, if 6, 2 bytes
  not read.
- **Version 1**, otherwise: the 16 bytes at `a` are read, byte `a` MUST be
  1, and the first block is the `n` bytes at `a + 16`, where `n` is the
  4 bytes at `a + 8`. A message starts with a header of 8 bytes: the type
  (2 bytes), the size of its data (2 bytes), its flags (1 byte) and 3 bytes not
  read. The message count (at `a + 2`) is not read.

Messages follow one another from the start of each block: a message header,
then the data, which MUST end within the block. In version 1 the messages
fill the block: a remainder shorter than a message header rejects the input.
In version 2 such a remainder is a gap, and ends the block.

A **continuation message** (type 0x10) adds a block. Its data is an address
`o`, which MUST be defined, and a length `l`. In version 1 the block is
the `l` bytes at `o`. In version 2, `l` MUST be at least 8, the `l`
bytes at `o` MUST lie within the file and start with `OCHK`, and the
block is the `l − 8` bytes at `o + 4`. Blocks are read in the order they
are added. A continuation message with flag bit 1 (0x02, shared), a block
that starts where an earlier block of the same header starts reject the input; a header of
more than 1000 blocks refuses it, the HDF5 reader's budget `hdf5.max_header_blocks`, which a caller
raises ([hdf5.md §8.3](../hdf5/spec.md#83-checks); `budget: an object header of more than 1000 blocks
(limit "hdf5.max_header_blocks")`), as does a version 2 B-tree more than 16 levels deep
(`hdf5.max_btree2_depth`), wherever the walk reads it.

The header's **messages** are the messages of all its blocks other than
continuation messages, in order. Message types that [§7.3](#73-groups-and-links)–[§7.6](#76-attributes) do not read are
ignored, their data not decoded. Where those sections read **the** message of
a type, the header MUST have at most one message of that type (exactly one
where it is required), and that message's flag bit 1 (shared) MUST be clear.

### 7.3 Groups and links

A group's **links** map names (byte strings) to targets: an object header
address (a **hard** link), a path (a **soft** link), or neither (any other
kind of link). **Opening** a group reads all its links from its object header
([§7.2](#72-object-headers)), and every check below applies to every link, whether or not it is
used.

- The header MUST NOT have both a symbol table message (type 0x11) and a link
  info message (type 0x02). With neither, the object is not a group and the
  input is rejected.
- **Symbol table** (old-style groups). The message's data is the address of a
  version 1 B-tree and the address of a local heap; both MUST be defined.
  - The local heap: the 32 bytes at its address start with `HEAP` and then
    version 0. Its data segment is the `n` bytes at the address at byte 24,
    which MUST be defined, where `n` is the length at byte 8.
  - The B-tree is read (below) with node type 0 and keys of 8 bytes. The
    children of its leaves are symbol table nodes.
  - A symbol table node at `b`: the 8 bytes at `b` start with `SNOD`,
    byte 4 MUST be 1, and bytes 6–7 are its number of entries `k`. The
    entries are the `40k` bytes at `b + 8`. Each is a name offset (8 bytes)
    and an object header address (8 bytes, which MUST be defined); its other
    24 bytes are not read. The name is the data segment's bytes from the
    offset up to the first NUL: the offset MUST be less than the segment's
    size, and a NUL MUST occur at or after it within the segment. The link is
    hard.
- **Link info** (new-style groups). Byte 0 (the version) MUST be 0; byte 1
  holds flags. After 8 more bytes if flag bit 0 is set come the address of a
  fractal heap and the address of a name index.
  - **Compact:** if the heap's address is undefined, the links are the
    header's link messages (type 0x06), none of which may have flag bit 1
    (shared) set.
  - **Dense:** otherwise the name index MUST be defined; it is a version 2
    B-tree of type 5 ([§7.4](#74-version-2-b-trees-and-fractal-heaps)), each of whose records is a 4-byte hash (not read)
    and a 7-byte heap ID. The links are the fractal heap's objects ([§7.4](#74-version-2-b-trees-and-fractal-heaps)) with
    those IDs, each a link message. Link messages in the header are not read.
- **Link message.** Byte 0 (the version) MUST be 1; byte 1 holds flags `G`.
  Then come: the link's type (1 byte) if `G & 8`, else type 0; 8 bytes if
  `G & 4`; 1 byte if `G & 16`; the length `n` of the name in
  `2^(G & 3)` bytes; the name, `n` bytes. A link of type 0 is hard: an
  address follows, which MUST be defined. A link of type 1 is soft: a 2-byte
  length `m` follows, then its path, `m` bytes. For any other type nothing
  more is read here (the source metadata reads its value, [§7.9](#79-source-metadata-structures)).

Two links of a group with the same name reject the input.

**Following** a group's link: a hard link leads to its address. A soft
link's path MUST start with `/`: the path `/` leads to the root group;
otherwise the bytes after the first `/` are split at every `/`, and the
parts are looked up in turn, from the root group, as links of the group each
leads to (each group is opened); each part MUST be a hard link, and the path
leads where the last one does. A soft link with a relative path, a link that
is neither hard nor soft, and a part that is missing or not hard reject the
input.

**Version 1 B-trees.** A tree has a node type and a key size `K`. A node at
`b`: the 24 bytes at `b` start with `TREE`, byte 4 MUST be the node type,
byte 5 is its level `L` and bytes 6–7 its number of entries `e` (the
sibling addresses are not read). Its entries are the `e(K + 8) + K` bytes at
`b + 24`: key 0, child 0, key 1, child 1, ..., child `e − 1`, key `e`,
each child an address, which MUST be defined. The children of a node of level
`L > 0` are nodes, whose level MUST be `L − 1` (the root's level is not
checked); the children of a leaf (`L = 0`) are symbol table nodes (type 0)
or chunks (type 1, [§7.5](#75-datasets-and-chunks)), where key `i` describes child `i`. Within one
tree, a node or a symbol table node read twice (at the same address) rejects
the input.

### 7.4 Version 2 B-trees and fractal heaps

Dense groups and dense attributes keep their links and attribute messages as
objects of a fractal heap, indexed by a version 2 B-tree; datasets of
several unlimited dimensions index their chunks by one ([§7.5](#75-datasets-and-chunks)).

**Version 2 B-trees.** A tree of type `T` at `a`: the 38 bytes at `a`
start with `BTHD`, then version 0 and type `T` (byte 5). Its fields:

| field | bytes | at |
|---|---|---|
| node size `N` | 4 | 6 |
| record size `R` | 2 | 10 |
| depth `D` | 2 | 12 |
| the root node's address (if undefined, the tree has no records) | 8 | 16 |
| the root's number of records | 2 | 24 |

`R` MUST be 24, 11 or 17 for type 1, 5 or 8 ([§7.5](#75-datasets-and-chunks) gives the record sizes
of types 10 and 11), and `N` MUST be at least `10 + R`. A `D` of more than 16 refuses the input,
the HDF5 reader's budget `hdf5.max_btree2_depth`, which a caller raises
([hdf5.md §8.3](../hdf5/spec.md#83-checks); `budget: a version 2 B-tree more than 16 levels deep
(limit "hdf5.max_btree2_depth")`), wherever the walk reads the tree ([§7.2](#72-object-headers)).

- **Sizes** (exact integer arithmetic): a leaf holds at most
  `M(0) = floor((N − 10) / R)` records, and a record count takes
  `c = floor(log2(M(0)) / 8) + 1` bytes. For each depth `d` from 1 to
  `D`, a child pointer in a node of depth `d` takes
  `P(d) = 8 + c + S(d − 1)` bytes, where `S(0) = 0`; such a node holds at
  most `M(d) = floor((N − 10 − P(d)) / (R + P(d)))` records, which MUST be
  at least 1; `C(0) = M(0)`, `C(d) = (M(d) + 1) × C(d − 1) + M(d)`, and
  `S(d) = floor(log2(C(d)) / 8) + 1`.
- **Nodes.** A node of depth `d` with `k` records at `b`: a leaf
  (`d = 0`) is the `6 + kR` bytes at `b` and starts with `BTLF`; an
  internal node is the `6 + kR + (k + 1)P(d)` bytes at `b` and starts with
  `BTIN`. Byte 4 MUST be 0 and byte 5 MUST be `T`. Its records are the
  `k` records of `R` bytes from byte 6. An internal node's records are
  followed by `k + 1` child pointers: an address, which MUST be defined; the
  child's number of records, in `c` bytes; and `S(d − 1)` bytes, not
  read. Each child is a node of depth `d − 1` with that many records.
- The root is a node of depth `D`. The tree's records are the records of all
  its nodes. A node read twice (at the same address) rejects the input.

**Fractal heaps.** A fractal heap at `a`: the 146 bytes at `a` start with
`FRHP` and version 0. Its fields:

| field | bytes | at |
|---|---|---|
| the heap ID length | 2 | 5 |
| the size of the I/O filters' information | 2 | 7 |
| the maximum size of a managed object `Q` | 4 | 10 |
| the address of the huge objects' B-tree | 8 | 22 |
| the table width `W` | 2 | 110 |
| the starting block size `S` | a length | 112 |
| the maximum direct block size `X` | a length | 120 |
| the maximum heap size `H`, in bits | 2 | 128 |
| the root block's address | 8 | 132 |
| the root indirect block's number of rows `Rr` | 2 | 140 |

The I/O filters' size MUST be 0 (filtered heaps
are rejected); `W`, `S` and `X` MUST be powers of 2, with `X ≥ S`;
`H` MUST be from 1 to 64 and `Q` at least 1. Let `O = ceil(H / 8)`,
`Ln = min(ceil(log2(X) / 8), floor(log2(Q) / 8) + 1)` and
`Dr = log2(X) − log2(S) + 2` (the number of rows of direct blocks).

An object is read by its **heap ID**, which MUST have the heap ID length. Its
first byte shifted right by 4 bits gives its kind:

- 0, a **managed** object. The ID MUST have at least `1 + O + Ln` bytes:
  after the first byte, `O` bytes are the object's heap offset `x` and
  `Ln` bytes its length `n`. The root block's address MUST be defined. If
  `Rr = 0` the root is a direct block of size `S` at heap offset 0, and
  holds the object; otherwise the root is an indirect block of `Rr` rows at
  heap offset 0, which leads to the direct block holding `x`:
  - An **indirect block** at `b`, with `r` rows, at heap offset `p`: the
    `13 + O` bytes at `b` start with `FHIB` and version 0, and its block
    offset (the `O` bytes at 13) MUST equal `p`. Row `i` holds `W`
    blocks of size `B(0) = S` or `B(i) = S × 2^(i − 1)` (`i ≥ 1`); row 0
    starts at heap offset `p` and each row where the previous one ends. The
    row `i` that holds `x` (if none does, the input is rejected) and the
    column `j = floor((x − q) / B(i))`, where `q` is the row's start, select
    the block's address, the 8 bytes at `b + 13 + O + 8(iW + j)`, which MUST
    be defined. If `i < Dr` it is the direct block of size `B(i)` at heap
    offset `q + jB(i)`; otherwise it is an indirect block at that heap
    offset with `log2(B(i)) − log2(S × W) + 1` rows (which MUST be at least
    1), searched the same way.
  - A **direct block** at `b`, of size `z`, at heap offset `p`: the
    `13 + O` bytes at `b` start with `FHDB` and version 0, and its block
    offset (the `O` bytes at 13) MUST equal `p`. The object MUST lie within
    the block (`p ≤ x` and `x + n ≤ p + z`); it is the `n` bytes at
    `b + x − p`.
- 1, a **huge** object: after the first byte, `min(L − 1, 8)` bytes (`L`
  being the ID length) are its key. The huge objects' B-tree MUST be defined;
  it is a version 2 B-tree of type 1, read in full the first time one of the
  heap's huge objects is read, whose records are an address (which MUST be
  defined), a length and a key, 8 bytes each, with no two keys equal. The
  object is the record with its key, which MUST exist: the record's length
  in bytes at its address.
- Any other kind (tiny objects, other ID versions) rejects the input.

### 7.5 Datasets and chunks

A dataset's object header has the dataspace message (type 0x01), the datatype
message (type 0x03) and the data layout message (type 0x08), all required,
and may have the fill value message (type 0x05) and the filter pipeline
message (type 0x0B) ([§7.2](#72-object-headers)).

- **Dataspace.** Byte 0 is the version, byte 1 the rank `k`, byte 2 flags.
  Version 1: the sizes start at byte 8, and rank 0 is a scalar. Version 2:
  byte 3 is the type (0 scalar, 1 simple, 2 null; any other type, or a scalar
  or null type with a rank other than 0, rejects the input), and the sizes
  start at byte 4. Other versions reject. Then come `k` sizes (8 bytes each,
  lengths) and, if flag bit 0 is set, `k` maximum sizes (8 bytes each).
- **Datatype.** The low 4 bits of byte 0 are the class and its high 4 bits the
  version, which MUST be 1, 2 or 3. Bytes 1–3 are the class bit fields (a
  24-bit integer), bytes 4–7 the size in bytes, and the properties start at
  byte 8.
- **Fill value.** Version 1 or 2: in version 2, if byte 3 is 0 there is no
  fill value; otherwise the value's size `s` is the 4 bytes at 4 and the value the `s`
  bytes at 8. Version 3: with bit 5 of byte 1 clear there is no fill value;
  otherwise `s` is the 4 bytes at 2 and the value the `s` bytes at 6. Other
  versions reject. Every byte of the value MUST be 0: chunks that are not
  allocated read as 0, as in Zarr ([§9](#9-arrays)). (No fill value message, or no fill
  value, also reads as 0.)
- **Filter pipeline.** Byte 0 is the version (1 or 2; others reject), byte 1
  the number of filters, and the filters start at byte 8 (version 1) or 2
  (version 2). A filter is its identifier (2 bytes); then, in version 1 or
  for an identifier of 256 or more, the length of its name (2 bytes); its
  flags (2 bytes, not read); its number of client data values `v` (2
  bytes); its name (in version 1 padded with zeros to a multiple of 8 bytes);
  `4v` bytes of client data; and in version 1, 4 more bytes if `v` is odd.
  Every filter MUST lie within the message. Without the message there are no
  filters.
- **Data layout.** Byte 0 is the version and byte 1 the layout class, which
  MUST be 2, chunked (compact and contiguous datasets are rejected).
  - Version 3: byte 2 is the dimensionality `m`, the 8 bytes at 3 the index
    address, and `m` dimensions of 4 bytes follow. The index is a version 1
    B-tree.
  - Version 4 or 5 (which HDF5 2.0 writes, with the same encoding of these
    fields): byte 2 holds flags, byte 3 is the dimensionality `m`, byte 4
    the size `e` of each dimension (from 1 to 8), then come `m` dimensions
    of `e` bytes, the index type (1 byte), the index's fields, and the index
    address (8 bytes). The index types are:

    | index type | index | its fields |
    |---|---|---|
    | 1 | a **single chunk** | if flag bit 1 is set, the chunk's size (8 bytes, a length) and filter mask (4 bytes, which an output requires to be 0, [§7.7](#77-rejection), [§7.9](#79-source-metadata-structures)) |
    | 2 | **implicit** | none |
    | 3 | a **fixed array** | 1 byte, not read (the page bits of the fixed array header are used) |
    | 4 | an **extensible array** | 5 bytes, not read (the extensible array header's parameters are used) |
    | 5 | a **version 2 B-tree** | 6 bytes (node size, split and merge percents), not read (the B-tree header's are used) |

    Other index types reject the input. With filters, flag bit 0 (partial
    edge chunks not filtered, which `H5Pset_chunk_opts` sets) means that
    each **partial edge chunk**, one whose grid coordinate `g` along some
    dimension of size `n` and chunk shape `k` has `(g + 1) × k > n`, is
    stored unfiltered, whatever filter mask the index records: it is read
    as a chunk whose filter mask has the bit of every filter of the
    pipeline set ([§7.9](#79-source-metadata-structures)), so an output rejects an image dataset
    (whose masks it requires to be 0, [§7.7](#77-rejection)) with such a chunk. A single chunk index without flag bit
    1, and an implicit index, with filters reject the input.
  - Other versions reject the input.

  The dimensionality `m` MUST be the rank plus 1, and the last dimension
  MUST equal the datatype's size; the others are the **chunk shape**, each of
  which MUST be from 1 to 2^53 − 1. A null dataspace rejects the input.

The **chunk grid** has `ceil(n / c)` chunks along each dimension, of size
`n` and chunk size `c`; the number of chunks, their product, MUST be at
most 2^53 − 1. A chunk's **byte count** is the product of the chunk shape and
the datatype's size. Where an index needs it, the **maximum grid** has
`ceil(m / c)` chunks along each dimension, `m` its maximum size (its size
when the dataspace has no maximum sizes); a maximum with all 64 bits set is
**unlimited**, which only the extensible array index allows; any other
maximum MUST be at least the size and at most 2^53 − 1, and the product of
the limited dimensions' chunk counts MUST be at most 2^53 − 1. A **row-major
index** over a grid numbers its coordinates with the last dimension fastest.

**Allocated chunks.** If the index address is undefined, no chunk is
allocated. Otherwise the index gives the allocated chunks, each with grid
coordinates, an address and a size. No two may have the same coordinates;
without filters, the size MUST equal the byte count; the size MUST be at least
1; and the chunk (its size in bytes at its address) MUST lie within the file.

- **Version 1 B-tree:** read ([§7.3](#73-groups-and-links)) with node type 1 and keys of
  `8 + 8m` bytes. A leaf's child `i` is a chunk's address, and its key
  `i` holds the chunk's size (4 bytes), its filter mask (4 bytes, which an
  output requires to be 0, [§7.7](#77-rejection)) and `m` offsets (8 bytes each). The last offset MUST be 0, and each
  of the others MUST be a multiple of the chunk shape along its dimension and
  less than the dimension's size; divided by the chunk shape they are the
  chunk's coordinates.
- **Single chunk:** the grid MUST have exactly one chunk. It is the chunk at
  the index address, at coordinates 0, whose size is the layout message's with
  filters, and the byte count without.
- **Implicit:** every chunk of the grid is allocated, the byte count in
  size: the chunk at coordinates `x` is at `a + iB`, `a` the index
  address, `B` the byte count and `i` the row-major index of `x` over the
  maximum grid (which MUST have no unlimited dimension). The grid's last chunk
  MUST lie within the file.
- **Fixed array:** the maximum grid MUST have no unlimited dimension. The
  28 bytes at the index address start with `FAHD` and version 0; its fields:

  | field | at |
  |---|---|
  | the client ID, which MUST be 1 with filters and 0 without | byte 5 |
  | the entry size `E`, which MUST be 8 without filters and from 13 to 20 with | byte 6 |
  | the page bits `g` | byte 7 |
  | the number of entries `n`, which MUST equal the number of chunks of the maximum grid | the 8 bytes at 8 |
  | the data block's address `d` (if undefined, no chunk is allocated) | the 8 bytes at 16 |

  The 14 bytes at `d` start with `FADB`, version 0,
  and the client ID. Entry `i` is the chunk whose row-major index over the
  maximum grid is `i`; an entry whose coordinates lie outside the grid (data
  beyond the dataspace) is not a chunk of the dataset.
  - If `n ≤ 2^g`, the entries are the `nE` bytes at `d + 14`.
  - Otherwise the entries are in `P = ceil(n / 2^g)` pages. The
    `ceil(P / 8)` bytes at `d + 14` are a bitmap: page `j` is
    initialized if bit `0x80 >> (j mod 8)` of its byte `floor(j / 8)` is
    set. Page `j` is at `d + 14 + ceil(P / 8) + 4 + j(2^g E + 4)` and holds
    entries `j 2^g` to `min((j + 1) 2^g, n) − 1`, `E` bytes each. An
    initialized page is read; a page that is not has no allocated chunks.

  An entry is the chunk's address (8 bytes; if undefined, the chunk is not
  allocated) and, with filters, its size (the next `E − 12` bytes, a length)
  and its filter mask (the last 4 bytes, which an output requires to be 0, [§7.7](#77-rejection)).
- **Extensible array:** the maximum grid MUST have exactly one unlimited
  dimension `u`. Let `D` be the product of the other dimensions' maximum
  chunk counts and `L = G × D`, `G` the grid's chunk count along `u`. The
  chunk at coordinates `x` is the array's element `x_u × D + j`, `j` the
  row-major index of the other coordinates over their maximum grid. Elements
  from `L` on hold no chunk of the grid and are not read; an element whose
  coordinates lie outside the grid is not a chunk of the dataset. An element
  is an entry as for a fixed array.
  - **Header:** the 68 bytes at the index address start with `EAHD` and
    version 0; its fields:

    | field | at |
    |---|---|
    | the client ID (1 with filters, 0 without) | byte 5 |
    | the element size `E` (8 without filters, 13 to 20 with) | byte 6 |
    | the maximum index bits `b` | byte 7 |
    | the index block's element count `I` | byte 8 |
    | the data blocks' minimum element count `M` | byte 9 |
    | the super blocks' minimum data block count `P` | byte 10 |
    | the page bits `g` | byte 11 |
    | the index block's address (if undefined, no chunk is allocated) | the 8 bytes at 60 |

    `M` and `P` MUST be powers of 2, `b` from `log2(M)` to 64,
    `g` at most 64, and `2 log2(P)` at most `S = 1 + b − log2(M)`, the
    number of super blocks. Super block `s` (from 0) has `2^floor(s / 2)`
    data blocks of `N(s) = 2^floor((s + 1) / 2) × M` elements each; its
    elements follow those of the super blocks before it, which follow the
    `I` elements of the index block. Block offsets take `O = ceil(b / 8)`
    bytes.
  - **Index block:** the 14 bytes at its address start with `EAIB`, version
    0 and the client ID; its `I` elements follow, then the addresses of the
    `2(P − 1)` data blocks of super blocks 0 to `2 log2(P) − 1` in order,
    then those of super blocks `2 log2(P)` to `S − 1`, 8 bytes each.
  - **Super block** `s`, at a defined address: the `14 + O` bytes at it
    start with `EASB`, version 0 and the client ID. When `N(s) > 2^g` its
    data blocks are **paged**, in `K = N(s) / 2^g` pages each, and
    `ceil(K / 8)` bytes per data block follow: page `k` of data block `d`
    is initialized when bit `0x80 >> (q mod 8)` of byte `floor(q / 8)` is
    set, `q = dK + k`. The addresses of its data blocks follow, 8 bytes
    each.
  - **Data block** of `N` elements, at a defined address: the `14 + O`
    bytes at it start with `EADB`, version 0 and the client ID. Unless it is
    paged, its elements follow. A paged data block's pages start 4 bytes
    later, each of `2^g` elements followed by 4 bytes; a page that is not
    initialized holds no chunk and is not read. A data block of the index
    block MUST NOT be paged.
- **Version 2 B-tree:** read as [§7.4](#74-version-2-b-trees-and-fractal-heaps) says, of type 10 without filters,
  whose records are `8 + 8k` bytes for rank `k`, or of type 11 with,
  whose records are from `13 + 8k` to `20 + 8k` bytes. A record is the
  chunk's address (8 bytes, which MUST be defined); with filters, its size
  (a length of the record's size minus `12 + 8k` bytes) and filter mask (4
  bytes, which an output requires to be 0, [§7.7](#77-rejection)); then its `k` coordinates (8 bytes each), each
  less than the grid's chunk count along its dimension.

### 7.6 Attributes

Reading an object's **attributes** reads its object header's attribute
messages (type 0x0C), none of which may have flag bit 1 (shared) set, and its
attribute info message (type 0x15), if any:

- **Attribute info.** Byte 0 (the version) MUST be 0; byte 1 holds flags.
  After 2 more bytes if flag bit 0 is set come the address of a fractal heap
  and the address of a name index. If the heap's address is defined (**dense
  attributes**), the name index MUST be defined; it is a version 2 B-tree of
  type 8 ([§7.4](#74-version-2-b-trees-and-fractal-heaps)), each of whose records is a heap ID (8 bytes), message flags
  (1 byte, whose bit 1, shared, MUST be clear) and 8 bytes not read. The
  attributes are then also the fractal heap's objects with those IDs, each an
  attribute message.
- **Attribute message.** Byte 0 is the version, which MUST be 1, 2 or 3;
  byte 1 holds flags (in versions 2 and 3; version 1 has none); the 2-byte
  sizes of the name, the datatype and the dataspace are at 2, 4 and 6. The
  name starts at byte 8, or 9 in version 3. Then come the datatype, the
  dataspace and the data, each right after the previous; in version 1 the
  name, the datatype and the dataspace are each padded to a multiple of 8
  bytes. The attribute's **name** is the name's bytes up to the first NUL (all
  of them if there is none).

Every attribute's name is read; two attributes with the same name reject the
input. An attribute's **value** is read only where the convention reads the
attribute: its flag bits 0 and 1 (shared datatype or dataspace) MUST be
clear; its datatype and dataspace ([§7.5](#75-datasets-and-chunks)) MUST lie within the message; the
dataspace MUST NOT be null; its element count is the product of its sizes (1
for a scalar); and its data, the next count × datatype size bytes, MUST lie
within the message.

### 7.7 Rejection

A zarrifier MUST reject the input when a rule of [§7.1](#71-hdf5-structures)–[§7.6](#76-attributes) fails for a structure that
the convention's [§2](#2-the-source)–[§4](#4-output) read, and when the convention gives it no layout:
wherever it says that the input is rejected, or that something MUST hold
and it does not, except the rejections by the output below, which refkv's convention makes. It
also rejects an input whose reads need more than 4096 rounds (each round the reads that what was
read so far calls for, all at once), the budget `ims.max_rounds`, which a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)) (`budget: more than 4096 rounds of
dependent reads (limit "ims.max_rounds")`), and one past the references' budget
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)). The walk of the source metadata
([formats/ims/source-model.md](source-model.md#the-walk)) never rejects the
input: what it cannot read is not described, and its bytes are gaps. Past its budgets it
refuses the input: more than 100000 objects, and 5 for each `Data` dataset, the budget
`ims.max_objects` (`budget: more than 100000 objects, and 5 for each of the N Data datasets
(limit "ims.max_objects")`), and objects more than 64 links deep, the budget `ims.walk_depth`
(`budget: objects more than 64 links deep (limit "ims.walk_depth")`), each of which a caller
raises ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)).

**Rejected by the output.** These rejections are refkv's convention's, of the description the
parser returned ([§7.10](#710-the-description)), for an output of refkv's: a dataset's filters that
are not a pipeline [§2.2](#22-the-imaris-layout) presents; a datatype not in its table; datasets of
different data types, or of one level that differ in image size, chunk shape or filters
([§2.2](#22-the-imaris-layout)); an image dataset's chunk whose filter mask is not 0
([§7.5](#75-datasets-and-chunks)); a level of more than one z plane where level 0 has one
([§4](#4-output)); and an extent that is infinite ([§3](#3-metadata)). An input that only these
reject has an IR and a description.

### 7.8 Chunk references

Each allocated chunk of dataset `(r, t, c)` at coordinates
`(i, j, k)` that is not wholly outside the image (that is,
`i × cz < Zr`, `j × cy < Yr` and `k × cx < Xr`) is the entry
`<r>/c/<coords>` with the single range `(0, address, size)`, or, with Fletcher32 in the pipeline, `(0,
address, size − 4)`; the coords are `t`, `c`, `i` (each only when its axis is present), `j`, `k`.
Chunks in the padding are not output, and unallocated chunks have no entry.
HDF5 stores edge chunks whole, like Zarr, so a chunk's bytes decode to its
Zarr chunk. (A single range's payload is at most 21 bytes, within the limit
of [§1.2](../../spec/zarrify.md#12-input).)

<a id="type-imschunk"></a>**`ImsChunk`**, the reference of the allocated chunk at `(i, j, k)`
of dataset `(r, t, c)` ([§7.5](#75-datasets-and-chunks) gives its address and size):

| part | range | presence | value |
|---|---|---|---|
| the chunk | source range `(0, address, size)`, less a Fletcher32 checksum's 4 bytes | required | the chunk's bytes as HDF5 stores them, zlib streams for deflate |

### 7.9 Source metadata structures

The walk of the source metadata
([formats/ims/source-model.md](source-model.md#the-walk)) reads, besides [§7.1](#71-hdf5-structures)–[§7.6](#76-attributes):

| structure | how the walk reads it |
|---|---|
| **Datasets of every layout** | A layout message of version 3, 4 or 5 of class 0 (compact: the data's size in 2 bytes at byte 2, the data from byte 4), class 1 (contiguous: the address at byte 2, undefined when the storage is not allocated, and the size at byte 10) or class 2 (chunked, as [§7.5](#75-datasets-and-chunks)). Class 3 is a **virtual dataset**, whose data is elsewhere and not read. The fill value message's value is its data (none when the message says it has none), which MUST be empty or of the datatype's size |
| **Datatype messages** | Versions 1 to 5 ([§7.5](#75-datasets-and-chunks) reads versions 1 to 3 for the image; later versions keep the same fields) |
| **The global heap** | The collections that an attribute's variable-length or region reference elements name, and their objects (below) |
| **Filter masks** | A chunk's filter mask ([§7.5](#75-datasets-and-chunks): in a version 1 B-tree's key, a single chunk's layout message, an array index's entry or a version 2 B-tree's record) may be any value: bit `i` set means that the pipeline's filter `i` (from 0, in pipeline order) was not applied to the chunk. A partial edge chunk of a dataset with layout flag bit 0 ([§7.5](#75-datasets-and-chunks)) has every filter's bit set. Any filter pipeline is read; the chunks are not decoded |
| **Attribute data** | An attribute message lies in the file in one run: in the block of the object header that holds it ([§7.2](#72-object-headers)), or as a fractal heap object ([§7.4](#74-version-2-b-trees-and-fractal-heaps): a managed object within its direct block, a huge object at the address its record gives). Its data is the run's bytes from where [§7.6](#76-attributes) places it |
| **Null dataspaces** | A dataset's or an attribute's null dataspace ([§7.5](#75-datasets-and-chunks)) is read as such: it has no data |
| **Shared datatypes** | A dataset's datatype message with flag bit 1 (shared) set holds a shared message instead of a datatype: byte 0 is its version; in version 1 the address is the 8 bytes at byte 8, in version 2, and in version 3 when byte 1 (the type) is 2, the 8 bytes at byte 2; any other shared message leaves the datatype unread. The address MUST be defined; it is a committed datatype's object header ([§7.2](#72-object-headers)), whose datatype message (which MUST NOT be shared) is the datatype |
| **Links of other types** | A link message of a type other than 0 and 1 ([§7.3](#73-groups-and-links)) has, after its name, a 2-byte length `m` and its value, `m` bytes; when they do not lie within the message the link has no value |

**The global heap.** A collection at address `a`:

| field | bytes | value |
|---|---|---|
| signature | 4 | `GCOL` |
| version | 1 | 1 |
| reserved | 3 | |
| the collection's size | 8 | MUST be at least 16 and lie within the file |
| its objects | | from byte 16, each with its index (2 bytes), a reference count (2), 4 reserved bytes, its size (8) and its data, padded to a multiple of 8 bytes; an index of 0 (the free space) ends them |

The elements that name a collection's object:

| element | bytes | fields |
|---|---|---|
| an element of a variable-length datatype | 16 | its length (4 bytes), the collection's address (8) and the object's index (4) |
| a region reference (class 7, kind 1) | 12 | a collection's address (8 bytes) and an object's index (4) |

The address 0 or the undefined address names no collection.

### 7.10 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the file: what the profile reads of the Imaris layout
([§2.2](#22-the-imaris-layout)) and its metadata ([§3](#3-metadata)), in Imaris's and HDF5's own
terms, for a projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). Its JSON Schema is
[ims/description.json](description.json). It holds none of an output's decisions: the data
type, axes, shapes, chunks and codecs ([§2.2](#22-the-imaris-layout), [§4](#4-output)), the unit,
extents and time step ([§3](#3-metadata)), the scales, translations, name and the `omero` channels'
labels, colors and windows ([§4](#4-output)) are the projection's.

It is a JSON object with these members:

| member | value |
|---|---|
| `levels` | each level `r`, in order, of its first dataset: `image_size`, its `(Zr, Yr, Xr)`; `chunk`, its chunk shape (z, y, x); and `filters`, its filter ids in pipeline order |
| `datatype` | the first dataset's datatype: `class`, `size` in bytes, `signed` (bit 3 of a fixed-point datatype's bit fields) and `byte_order` (`little` or `big`, by bit 0, of a fixed- or floating-point datatype; null for another class) |
| `times`, `channels` | `T` and `C` |
| `data` | each dataset `(r, t, c)`, in the order read: `level`, `time` and `channel`; `chunks`, the id of the IR element whose members are its chunks, null when it has none allocated; `grid`, its chunk grid's size (z, y, x); `object`, the id of its object's IR element, which keys its stored array, null when the IR has none; its `datatype`, `image_size`, `chunk` and `filters`, as `levels` and `datatype` give them; and `masked`, the number of its allocated chunks whose filter mask is not 0 |
| `info` | the metadata's attributes as [§3](#3-metadata) reads them: `image`, of `Image`, `ext_min` and `ext_max` (each axis's decimal or null), `unit` and `name` (text or null); `channels`, of each `Channel c`: `name`, `color_mode`, `color_table_length` (text or null), `color` (3 decimals or null), `color_range` (2 decimals or null), `color_table`, the color table's text, null when it is absent or was not read (the base color decides the color first, or `ColorTableLength` is not an integer), and `color_table_size`, the bytes of the data of the dataset that holds it, null for an attribute's or none; `time_points`, when `T > 1`, `first` and `last`, the texts of `TimePoint1` and `TimePoint<T>`, else null |
| `objects` | the number of objects the walk visited ([formats/ims/source-model.md](source-model.md#the-walk)) |

A text is the attribute's text by [§2.1](#21-attributes-as-text), at any length: the 256-byte
limit on names and labels ([§4](#4-output)) is the projection's.

refkv's projection makes every decision of [§3](#3-metadata) and [§4](#4-output) from the
description, through its plan of the image, after it checks the rejections by the output
([§7.7](#77-rejection)); the parser makes none, and checks only what
[§2.2](#22-the-imaris-layout)–[§4](#4-output) reject otherwise.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 8. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's IMS profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node would declare it when, and only when, the node has source metadata; in this
convention no other node has any, so the root alone declares it. The root has, in its attributes,
the members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the CMO of [§1](#1-declaration) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) | required | the property (below) |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "ims", "version": N, "source": {"url": "<U>", "size": Z}}
```

`N` is the convention's version. The root has no source metadata member: the root's source
metadata, which would be the member `"ims"`, has no members in this convention
([§1](#1-declaration), [§5](#5-source-metadata)).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"ims"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the file |
| `size` | integer | optional | `Z`, the file's size in bytes, after `url`: present for a file input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§12](#12-the-sources-bytes)), which this convention's input always is |

There are no other members. The property holds no time and nothing about the program that made
the hierarchy, so that two conforming producers make equivalent hierarchies from the same source. A
separate convention records the program, on the root only: [spec/provenance.md](../../spec/provenance.md),
whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else; that layout is what a producer of the
format writes. A reader ignores the members it does not know, and the convention's JSON Schema
accepts them without checking them.

**The source metadata node.** The group `refkv_source`, a child of the root, would be the source
metadata node; in this convention it has neither source metadata nor arrays, so it has no
`zarr.json`. The reference to the source's bytes is under it, as a key that is not a node
([§12](#12-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§10](#10-images)) | the image, the root |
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
| `data_type` | string | required | a Zarr v3 data type, which [§2.2](#22-the-imaris-layout) gives |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | `0` |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` |

This document names its arrays' type, [`ImsArray`](#type-imsarray), after this one, by the members
it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape, `codecs`, `dimension_names` and
`attributes`); the members it does not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that order: `t` (time), `c`
(channel), `z`, `y`, `x` (space). `y` and `x` are always present; [§4](#4-output) says when the
others are.

**Codecs.** `codecs` is built from these, in the order of their step: at most one codec of each
step, and always one of step 3.

| step | codec | when |
|---|---|---|
| 3 | `{"name": "bytes"}` (no `configuration`) | a 1-byte data type |
| 3 | `{"name": "bytes", "configuration": {"endian": "little"}}`, or `"big"` | a larger data type |
| 4 | `{"name": "numcodecs.shuffle", "configuration": {"elementsize": s}}` | the bytes are byte-shuffled (HDF5's shuffle filter), `s` the data type's size |
| 5 | `{"name": "numcodecs.zlib", "configuration": {"level": 1}}` | the bytes are zlib streams (RFC 1950) |
| 5 | `{"name": "imagecodecs_lz4h5"}` | the bytes are HDF5 LZ4 streams (filter 32004) |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own (and its names for numcodecs' codecs) or imagecodecs-zarr's. This table
lists them, one row per codec, by name:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `imagecodecs_lz4h5` | imagecodecs-zarr | imagecodecs-zarr |  |
| `numcodecs.shuffle` | zarr-python | zarr-python |  |
| `numcodecs.zlib` | zarr-python | zarr-python |  |

refkv's `images` extra installs imagecodecs-zarr.

## 10. Images

The image is a group whose `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M}}`, where `M` is the OME-NGFF 0.5
object below. The image's other attributes are those of [§8](#8-attributes) (the convention's
declaration and property), and no other member is allowed. `M` is:

```json
{
  "version": "0.5",
  "multiscales": [{
    "name": "...",
    "axes": [{"name": "t", "type": "time", "unit": "second"}, ...],
    "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [...]}]}, ...]
  }]
}
```

Its types, from the group's document down:

<a id="type-imagegroup"></a>**`ImageGroup`**, the image's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `ome`, an [`OmeImage`](#type-omeimage), and the members of a [`Declaration`](#type-declaration): the image is the root, which declares the convention |

<a id="type-omeimage"></a>**`OmeImage`**, `M`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`Multiscale`](#type-multiscale) | required | one multiscale |
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`, only where [§4](#4-output) says so (**omero**) |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | optional | present only when [§4](#4-output) gives one (**Name**) |
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's arrays, in their order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | the pyramid levels, full resolution first |

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"t"`, `"c"`, `"z"`, `"y"` or `"x"` (**Axes**, [§9](#9-arrays)) |
| `type` | string | required | `"time"` for `t`, `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | an OME-NGFF unit ([§11](#11-units)), only when [§4](#4-output) gives one (**Scale**) |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"`, `"1"`, ... in order |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), followed by a [`Translation`](#type-translation) only where [§4](#4-output) gives one (**Translation**) |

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
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per channel, as [§4](#4-output) gives them (**omero**) |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present when the convention gives the channel a window: in this convention, but for a `float32` channel without `ColorRange` ([§4](#4-output)) |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

## 11. Units

Imaris's length unit symbols map to OME-NGFF units:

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

Any other symbol gives no unit (the scale is still used). `t` has the unit `second` when
[§4](#4-output) gives it a time step.

**Translations.** Where the convention places the image in space ([§4](#4-output),
**Translation**), the translation applies to every level, and is 0 for every axis it does not
name.

## 12. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by the format's own
specification. The input is a file ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): the entry
`refkv_source/file` is a reference whose single range is `(0, 0, Z)`, the whole file, `Z` its
size, and the root's [`Source`](#type-source) has the member `size`, `Z`. There is no such entry
when `Z` is 0.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/file` | object | the reference `(0, 0, Z)` | the file's bytes, whole; present when `Z` is not 0 |

No Zarr v3 or Zarr v2 reader opens a node at `refkv_source/file`.

**Checking the source** (informative). The source an archive references may change after it is made:
a file re-published under one name. The source table pins this reference's source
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

This entry is a reference, not a node.
