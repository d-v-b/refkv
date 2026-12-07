# FITS

The Zarr layout of a FITS file (`.fits`, `.fits.gz`, `.fits.bz2`): its images, its tables and its
headers, and the translation of its headers into JSON. The rules it shares with refkv's
other conventions are stated for it in [Part 3](#part-3-the-conventions-general-rules). How refkv produces this layout as a reference store, and
which files it accepts, is the FITS profile, [Part 2](#part-2-the-profile)
below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `4b0d3a7e-1c52-4f6a-9b8e-2d7f0c6a1e93` ·
Schema: [schema.json](schema.json)

Changes: [changes/fits/](changes/), one file per change.

Added 2026-10-24.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

**Draft.** This revision covers uncompressed images, multi-extension files,
tables and tile-compressed images (`ZIMAGE = T`, the `.fz` files `fpack`
writes) with the `RICE_1`, `GZIP_1`, `GZIP_2` and `NOCOMPRESS` algorithms;
`HCOMPRESS_1` and `PLIO_1` are rejected ([§9.3](#93-checks)). The design is
[formats/fits/plan.md](plan.md).

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§6](#6-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is on the source metadata node ([§10](#10-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

A FITS file is a sequence of **HDUs** (header-data units), each an integral
number of 2880-byte **blocks**: a **header** of 80-byte **cards**, 36 per
block, ending with `END` and padded with spaces to a block boundary, then the
**data**, padded with zero bytes to a block boundary. The first HDU is the
**primary**; each other is an **extension** named by its `XTENSION` card:
`IMAGE`, `TABLE` (an ASCII table) or `BINTABLE` (a binary table). FITS is the
FITS Standard 4.0 (IAU FITS Working Group, 2016/2018); card and keyword
names below are the standard's.

Unlike most of refkv's conventions, the hierarchy has no OME-NGFF metadata:
FITS axes are sky coordinates under projections, spectral axes and table
rows, not microscopy axes, and the world coordinate system is a header
convention that viewers and libraries interpret for themselves. This section
extends [§10](#10-attributes) ("Nothing else"): a
node's attributes are `zarr_conventions` and `refkv_zarrified` alone.

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | a [`Declaration`](#type-declaration) | the root ([§1](#1-declaration)) |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"fits"`, `version` the convention's version, `source.url` the file's URL and `source.size` its size |
| `zarr.json#/attributes/refkv_zarrified/fits` | attribute | [`FitsRoot`](#type-fitsroot) | the root's source metadata ([§5.1](#51-the-root)) |
| `<i>/zarr.json` | group | a [`Declaration`](#type-declaration) | HDU `i`'s node when it is empty, or a table's group ([§2](#2-hdus-and-nodes), [§4](#4-tables)) |
| `<i>/zarr.json` | array | [`FitsImageArray`](#type-fitsimagearray) | HDU `i`'s array when it is an image, not tile-compressed ([§3.1](#31-the-array)) |
| `<i>/zarr.json` | array | [`FitsTiledArray`](#type-fitstiledarray) | HDU `i`'s array when it is a tile-compressed image ([§3.3](#33-tile-compressed-images)) |
| `<i>/zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration), on every HDU's node |
| `<i>/zarr.json#/attributes/refkv_zarrified` | attribute | [`NodeProperty`](#type-nodeproperty) | on every HDU's node |
| `<i>/zarr.json#/attributes/refkv_zarrified/fits` | attribute | [`FitsNode`](#type-fitsnode) | the HDU's source metadata ([§5.2](#52-an-hdus-node)) |
| `<i>/c/<coords>` | chunk | [`FitsChunk`](#type-fitschunk) | every chunk of an image's array ([§9.4](#94-chunks)), or a [`FitsStreamChunk`](#type-fitsstreamchunk) in a compressed file |
| `<i>/c/<coords>` | chunk | [`FitsTiledChunk`](#type-fitstiledchunk) | a chunk of a tile-compressed image's array with at least one tile ([§3.3](#33-tile-compressed-images), [§9.4](#94-chunks)) |
| `<i>/rows/zarr.json` | array | [`FitsStructRowsArray`](#type-fitsstructrowsarray) | a binary table's rows as a `struct`, when its columns tile its row, with no chunk when `NAXIS2` is 0 ([§4.1](#41-rows-as-a-struct)) |
| `<i>/rows/zarr.json` | array | [`FitsRowsArray`](#type-fitsrowsarray) | any other table's rows as bytes, with no chunk when `NAXIS1 × NAXIS2` is 0 ([§4.2](#42-rows-as-bytes)) |
| `<i>/rows/c/<coords>` | chunk | [`FitsChunk`](#type-fitschunk) | every chunk of a table's rows ([§9.4](#94-chunks)), or a [`FitsStreamChunk`](#type-fitsstreamchunk) in a compressed file |
| `<i>/heap/zarr.json` | array | [`FitsHeapArray`](#type-fitsheaparray) | a table's heap, when it is not empty ([§4](#4-tables)) |
| `<i>/heap/c/<k>` | chunk | [`FitsHeapChunk`](#type-fitsheapchunk) | every chunk of a table's heap ([§9.4](#94-chunks)), or a [`FitsStreamChunk`](#type-fitsstreamchunk) in a compressed file |
| `refkv_source/file` | object | the reference `(0, 0, Z)`, `Z` the file's size | [the source's entries](#table-source): the file's bytes, whole ([§6](#6-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<i>` | the HDU's number, from 0 in file order, in decimal ([§2](#2-hdus-and-nodes)) |
| `<coords>` | the chunk's coordinates along the array's axes, in decimal, one key segment each (so it stands for as many segments as the array has axes: two for a table's rows as bytes, one as a `struct`) |
| `<k>` | the chunk's index along the heap, in decimal |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source
metadata of [§5.1](#51-the-root) as the member `"fits"`. Every HDU's node declares
it too, with the HDU's source metadata ([§5.2](#52-an-hdus-node)). A table's `rows`
and `heap` arrays have no attributes. Its CMO is:

```json
{
  "uuid": "4b0d3a7e-1c52-4f6a-9b8e-2d7f0c6a1e93",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/fits/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/fits/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a FITS source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"4b0d3a7e-1c52-4f6a-9b8e-2d7f0c6a1e93"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/fits/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-fits-v<N>/formats/fits/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/fits/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-fits-v<N>/formats/fits/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a FITS source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

There are no other members. The convention's version is in the URLs, and changes as
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**, says.

## 2. HDUs and nodes

The file's HDUs are numbered from 0 in file order. HDU `i` is the node at
the path **`<i>`** (`0`, `1`, …), a child of the root. `EXTNAME` and
`EXTVER` are metadata, not paths: `EXTNAME` is optional and repeats (`SCI`
four times in a WFPC2 file, 144 times in a Euclid frame, with `EXTVER` or
a dotted name telling them apart), so a reader finds `SCI,2` in the root's
table of HDUs ([§5.1](#51-the-root)).

An HDU's **kind**, by its mandatory cards ([§9.3](#93-checks)):

| kind | when | the node |
|---|---|---|
| **empty** | `NAXIS = 0` | a group with no children: the HDU's metadata alone (the empty primary of a multi-extension file; placeholder extensions with a full header, as HST's STIS writes `ERR` and `DQ`) |
| **image** | the primary with `NAXIS ≥ 1`, or `XTENSION = 'IMAGE'`, or `XTENSION = 'BINTABLE'` with `ZIMAGE = T` (a tile-compressed image, [§3.3](#33-tile-compressed-images)) | an array ([§3](#3-images)); an array with no chunks when some `NAXISn` (`ZNAXISn`) is 0 |
| **table** | `XTENSION = 'BINTABLE'` or `'TABLE'` otherwise | a group with the arrays `rows` and, when the heap is not empty, `heap` ([§4](#4-tables)) |

Random groups (`GROUPS = T`), tile-compressed tables (`ZTABLE = T`) and
extensions of any other `XTENSION` are rejected by the profile.

### 2.1 A compressed file

A **compressed file** is a FITS file compressed whole: one or more gzip members (RFC 1952,
`.fits.gz`) or bzip2 streams (`.fits.bz2`, as SDSS serves its frames), with nothing after them.
No byte range of it reaches a value: gzip's and bzip2's blocks start at bit offsets that only
decoding the stream finds, and a reader has to decode from a block's start to reach a value in it.
So every array with data has **one chunk**, of the array's shape, and that chunk is the whole
file, whichever of the file's HDUs the array holds. Decoding it gives the FITS file: the HDUs before the
array's, the array's bytes, its padding, and the HDUs after it. The chunk's codecs then keep the
array's bytes alone:

| codec, in the array's `codecs` | what it does in decoding |
|---|---|
| `{"name": "gzip", "configuration": {"level": 1}}`, or `{"name": "numcodecs.bz2", "configuration": {"level": 1}}` for bzip2 | decodes the file; decoding does not use the level |
| `{"name": "refkv.skip", "configuration": {"length": k, "keep": n}}` ([npy §4.4](../npy/spec.md#44-the-refkvskip-codec)) | keeps the `n` bytes at `k` of that: `k` the array's first byte in the decoded file, `n` its bytes |
| the `bytes` codec of [§3.1](#31-the-array) or [§4](#4-tables) | decodes those bytes, as in an uncompressed file |

`keep` is what several HDUs need, and any one image needs too: an array's data is followed by its padding to
a block, so even a file of one image decodes to more than the image's bytes unless they fill a
block, and `bytes` takes exactly its array's size. The other way to stop at an array's end, a chunk of its own
per HDU, has no ranges to cut: the stream is usually one gzip member, so an HDU has no stream of its
own. Offsets in the source metadata (`offset`, `data_offset`, [§5.1](#51-the-root)) are of the
decoded file, and the member `stream` says the file is compressed.

Everything else of the layout is as for the decoded file: the same nodes and arrays, the same
metadata, with this one chunk in place of the cut of [§13](#13-source-values-as-arrays). A
tile-compressed image's tiles are in the decoded file's heap, out of a reference's reach, and
a chunk of them needs a literal prefix ([§3.3](#33-tile-compressed-images)) that a whole stream cannot
carry: a compressed file with one is rejected ([§9.3](#93-checks)), and decompressing it first
leaves a `.fz` file this layout reads well.

**What it costs a reader.** Reading any value of an array fetches the whole file and decodes it into
memory, each time, as a gzip [NRRD](../nrrd/spec.md#42-compressed-encodings) and a deflated `.npz` member's reads do; and in a file of many HDUs, reading
each array does so again, since each chunk is the same stream. A reader that wants one chip of a
large mosaic should decompress the file first. What the layout gives such a file is a Zarr
hierarchy, its metadata in the archive without a read, and its values in any reader of Zarr.

## 3. Images

### 3.1 The array

**Data types**, by `BITPIX`:

| `BITPIX` | Zarr data type |
|---|---|
| 8 | `uint8` |
| 16 | `int16` |
| 32 | `int32` |
| 64 | `int64` |
| −32 | `float32` |
| −64 | `float64` |

<a id="type-fitsimagearray"></a>**`FitsImageArray`**, an image's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[NAXISn, …, NAXIS1]`: the data are stored with `NAXIS1` varying fastest, so the Zarr shape is the FITS axes reversed |
| `data_type` | string | required | by `BITPIX`, from the table above |
| `chunk_grid` | object | required | regular, the chunk shape that [§13](#13-source-values-as-arrays) gives (**Chunks**, below) |
| `fill_value` | number | required | 0 |
| `codecs` | array of object | required | `[{"name": "bytes", "configuration": {"endian": "big"}}]`, or `[{"name": "bytes"}]` for `uint8`. FITS data are big-endian |
| `dimension_names` | array of string | required | `axis<n>` for FITS axis `n`, in the array's order (`["axis2", "axis1"]` for a 2-D image): `CTYPEn` is optional, repeats and names a coordinate type, not a dimension |
| `attributes` | object | required | the declaration ([§1](#1-declaration)), a [`Declaration`](#type-declaration), with the HDU's source metadata ([§5.2](#52-an-hdus-node)), a [`FitsNode`](#type-fitsnode) |

**Chunks** ([§13](#13-source-values-as-arrays), contiguous values):
the data is the row-major array `V` of the array's shape, with elements of `|BITPIX| / 8`
bytes, at the HDU's data offset. It is cut as contiguous values with the **chunk limit
`L = 2^20` bytes** (1 MiB): whole planes when they are small, else bands of rows, else runs of
a row; an edge chunk along the cut axis is followed by zero bytes up to the whole chunk.

For example, a `10272 × 4755` float32 plane (a JWST mosaic's `SCI`) has rows
of 41088 bytes, so `floor(2^20 / 41088) = 25` rows per chunk and `k =
ceil(4755 / 25) = 191`. That count would pad its last chunk with 20 rows, over the 1024 bytes
[§13](#13-source-values-as-arrays) allows, so the plane is cut at the
first larger count within them: 317 chunks of shape `[15, 10272]`, with no padding. A `1100 × 1000` uint8 plane of 1100000 bytes, over
`L`, is cut along its rows into 2 chunks of 550 rows, `[550, 1000]`; a
20-plane stack of `128 × 256` int16 (64 KiB planes) into 2 chunks of 10
planes, `[10, 128, 256]`.

### 3.2 Value scaling

The array holds the stored values. FITS's value scaling, `physical = BZERO +
BSCALE × stored`, is not applied; `BSCALE`, `BZERO`, `BLANK` (the stored
value of an undefined integer pixel) and `BUNIT` are recorded in the node's
source metadata ([§5.2](#52-an-hdus-node)). That includes the unsigned
convention: a `BITPIX = 16` image with `BZERO = 32768` and `BSCALE = 1` is
`uint16` data stored as `int16`, and its array is `int16`.

### 3.3 Tile-compressed images

A tile-compressed image (the FITS tiled image compression convention, FITS
Standard 4.0 section 10) is a `BINTABLE` with `ZIMAGE = T` whose rows are the
**tiles** of an image of shape `[ZNAXISn, …, ZNAXIS1]` and `ZBITPIX`, each
tile of shape `[ZTILEn, …, ZTILE1]` (`ZTILE1 = ZNAXIS1` and the others 1 when
absent: a row per tile), numbered in storage order (the tile index along
axis 1 fastest). A row's `COMPRESSED_DATA` descriptor gives the tile's
stream in the heap, coded with `ZCMPTYPE`, or its `GZIP_COMPRESSED_DATA`
descriptor a gzip member of the tile's raw values instead (the writer's
fallback); a row with both null has no tile. A float image (`ZBITPIX < 0`)
whose table has `ZSCALE` and `ZZERO` columns is **quantized**: each tile's
stream codes 32-bit integers `I`, and its values are `(I − R + 0.5) × ZSCALE
+ ZZERO` for the subtractive dithers (`ZQUANTIZ`), `I × ZSCALE + ZZERO`
without one, in binary64 with each operation rounded
([spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic)), then the
array's type; `R` is the dither's random value, from cfitsio's table of
10,000 values (the Park–Miller generator from seed 1, each value as a
binary32), which tile `t` enters at `((t + ZDITHER0 − 1) mod 10000)` and
walks as cfitsio does (`unquantize.c`: the start `int(R_0 × 500)`, one
value per pixel, NaN pixels included, the index wrapping at 10,000); an
integer equal to `ZBLANK` (the row's, or the header's) is NaN, and
`−2147483646` is 0 under `SUBTRACTIVE_DITHER_2`. The tiles of an integer
image, and a float image's fallback tiles, are the values as stored.

<a id="type-fitstiledarray"></a>**`FitsTiledArray`**, the HDU's array: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[ZNAXISn, …, ZNAXIS1]` |
| `data_type` | string | required | the data type of `ZBITPIX` ([§3.1](#31-the-array)) |
| `chunk_grid` | object | required | regular, the chunk shape of the **Chunk grid** (below) |
| `fill_value` | number | required | 0 |
| `codecs` | array of object | required | `[{"name": "refkv.fits_tiles", "configuration": C}]`, `C` a [`FitsTilesConfiguration`](#type-fitstilesconfiguration) |
| `dimension_names` | array of string | required | the dimension names of [§3.1](#31-the-array) |
| `attributes` | object | required | as an image's ([§5.2](#52-an-hdus-node)): a [`Declaration`](#type-declaration) with a [`FitsNode`](#type-fitsnode); the table's cards (the image's, copied by the writer, among them) |

**Chunk grid.** The tile grid `[g_n, …, g_1]`, `g_j = ceil(ZNAXIS_j / ZTILE_j)`, is cut into
chunks of consecutive tiles: with `b` the decoded bytes of a tile
(`ZTILE1 × … × ZTILEn × |ZBITPIX| / 8`), `s_j = b × g_{j−1} × … × g_1` the bytes of one index
along axis `j`, and the limit `L = 2^20`, the cut axis `a` is the slowest axis with
`s_a ≤ L`, or axis 1 if none; a chunk holds `c` indexes along `a`, `c = ceil(g_a / k)` with
`k = ceil(g_a / max(1, floor(L / s_a)))`, one tile along each slower axis, and every tile
along each faster axis. The chunk shape is `ZTILE_j` along the slower axes, `c × ZTILE_a`
along `a`, and `ZNAXIS_j` along the faster axes; the grid is `g_j`, `ceil(g_a / c)` and 1. A
chunk's tiles are then consecutive in storage order. A DECam chip (4094 row tiles of 8184
bytes) has chunks of 128 rows, 32 of them; a Legacy Surveys brick (`100 × 100` float32 tiles
on `3600 × 3600`, a tile row of 1.44 MB) has chunks of 18 tiles, `[100, 1800]`, 72 of them.

<a id="type-fitstilesconfiguration"></a>**`FitsTilesConfiguration`**, the `refkv.fits_tiles`
codec's configuration `C`:

| member | type | presence | value |
|---|---|---|---|
| `compression` | string | required | `ZCMPTYPE` (`RICE_ONE` written `RICE_1`) |
| `parameters` | [`FitsTileParameters`](#type-fitstileparameters) | required | the `ZNAMEi`/`ZVALi` pairs |
| `zbitpix` | integer | required | `ZBITPIX` |
| `shape` | array of integer | required | `[ZNAXISn, …, ZNAXIS1]` |
| `tile_shape` | array of integer | required | `[ZTILEn, …, ZTILE1]` |
| `quantize` | string | required | `ZQUANTIZ` (`NO_DITHER` when absent) |
| `dither_seed` | integer | required | `ZDITHER0` (0 when absent) |

<a id="type-fitstileparameters"></a>**`FitsTileParameters`**, the `ZNAMEi`/`ZVALi` pairs:

| member | type | presence | value |
|---|---|---|---|
| `BLOCKSIZE` | integer | required | its `ZVALi`; 32 when absent |
| `BYTEPIX` | integer | required | its `ZVALi`; 4 when absent |

**Chunks.** A chunk with at least one tile is present; its bytes are a **prefix** followed by
its tiles' streams in storage order, and its reference is the prefix as a literal range
followed by the ranges of the streams ([§9.4](#94-chunks), [`FitsTiledChunk`](#type-fitstiledchunk)).
A chunk whose tiles are all absent has no entry and reads as the fill value.

<a id="type-fitstilesprefix"></a>**`FitsTilesPrefix`**, a chunk's prefix, little-endian:

| part | encoding | value |
|---|---|---|
| count | `u32` | `N`, the chunk's tile count |
| first | `u32` | the storage index of its first tile |
| records | `N` records of 32 bytes | a [`FitsTileRecord`](#type-fitstilerecord) each |

<a id="type-fitstilerecord"></a>**`FitsTileRecord`**, 32 bytes:

| part | encoding | value |
|---|---|---|
| length | `u32` | the stream's length (0: no tile) |
| kind | `u32` | its kind (0: `COMPRESSED_DATA`; 1: `GZIP_COMPRESSED_DATA`) |
| zblank | `i32` | the tile's `ZBLANK` (its row's, else the header's, else 0) |
| flags | `u32` | bit 0: the table has `ZSCALE` and `ZZERO`; bit 1: a `ZBLANK` was given |
| zscale | `f64` | `ZSCALE` (the row's; 0 without the columns) |
| zzero | `f64` | `ZZERO` (the row's; 0 without the columns) |

**Decoding** (the codec): each tile's stream by its kind and `compression`:

| `compression` | the stream |
|---|---|
| `RICE_1` | as cfitsio's `fits_rdecomp`, `_short` and `_byte` for `BYTEPIX` 4, 2 and 1 |
| `GZIP_1` | a gzip member of big-endian values |
| `GZIP_2` | the same with the values' bytes shuffled, the first bytes of every value first |
| `NOCOMPRESS` | the big-endian values |

Each tile's values are then dequantized as above when quantized, and placed at the tile's position in the chunk (the
tile's coords less the first tile's, times the tile shape); an edge tile is smaller than the
tile shape; the chunk's other pixels are 0.

The main table (the descriptors) is in the file's bytes ([§6](#6-the-sources-bytes)) and
is not an array; its columns are its header's cards (`TTYPEn`, `TFORMn`, ...), in its
node's source metadata ([§5.2](#52-an-hdus-node)).

## 4. Tables

A binary table is rows of `NAXIS1` bytes, `NAXIS2` of them, each a
concatenation of its `TFIELDS` columns' fields with no padding, then, after
`THEAP` bytes from the start of the data (`NAXIS1 × NAXIS2` when the card is
absent), the **heap** of variable-length arrays, the last of the `PCOUNT`
supplemental bytes. An ASCII table is rows of text and has no heap. A table's
group holds the arrays `<i>/rows` and `<i>/heap`, and the column definitions are
in the group's source metadata ([§5.2](#52-an-hdus-node)).

### 4.1 Rows as a struct

A binary table's rows are an array of one `struct` element per row, the columns its fields, as
the HDF5 convention presents a compound ([hdf5 §3.1](../hdf5/spec.md#31-data-types)). A chunk is whole
rows of the file, big-endian, as an image's are; nothing is copied. A column's `TFORMn` is `rTa`:
a repeat count `r` (1 when absent), a letter `T`, and text `a` that no field depends on.

| `T` | a value | the field's data type |
|---|---|---|
| `L` | a logical | `uint8`: the byte as stored, `T`, `F` or 0 |
| `X` | `r` bits | `ceil(r / 8)` values of `uint8`, the bits as stored |
| `B` | an unsigned byte | `uint8` |
| `I`, `J`, `K` | a signed integer | `int16`, `int32`, `int64` |
| `E`, `D` | a float | `float32`, `float64` |
| `C`, `M` | a complex number | `complex64`, `complex128` |
| `A` | `r` characters | one `{"name": "null_terminated_bytes", "configuration": {"length_bytes": r}}`: the bytes as stored, the trailing spaces kept |
| `P`, `Q` | a variable-length array's descriptor | `{"n": I, "o": I}`, a nested `struct`, `I` `int32` for `P` and `int64` for `Q`: its element count and its offset in the heap; `r` is at most 1 |

A column of `r` values of a type other than `A`, with `r` above 1, has a nested `struct` of the
fields `0`, `1`, … `r − 1`, since a field of a Zarr `struct` has no shape (`TDIMn` is
metadata, in the column's `dim`). A logical is not `bool` because a `bool` is the byte 0 or 1,
and `F` is neither. A column with `r = 0` has no bytes and no field. The values are the stored
ones: `TSCALn`, `TZEROn` and `TNULLn` are recorded in the column's source metadata and not applied,
as [§3.2](#32-value-scaling) says of an image's.

**A column's name.** A field is named `TTYPEn`, its spaces trimmed, or `col<n>` when
that card is absent or blank. A column's `field` ([`FitsColumn`](#type-fitscolumn)) gives the name.

**Variable-length columns stay out.** The field of a `P` or `Q` column holds its descriptor, not
its values, which stay in the `heap` array as bytes. A row's elements are of one size, and a
variable-length array's values are of a size that differs by row, outside the row; no Zarr data type
holds them by reference to the file's bytes, without copying them or their offsets out of the
heap. A reader finds row `k`'s values at `o` bytes into `heap`, `n` values of the column's type,
big-endian.

**When the rows stay bytes.** The rows are [bytes](#42-rows-as-bytes) when a field cannot be
written, and the node's `not_struct` ([§5.2](#52-an-hdus-node)) gives the first of these that
holds, in this order:

| `not_struct` | when |
|---|---|
| `ascii` | the table is an ASCII table: a column is text a reader parses by its `TFORMn` |
| `form` | a `TFORMn` is not of the table above (no letter, another letter, or a `P` or `Q` of `r` above 1) |
| `names` | two columns have one name (FITS forbids it, case aside; a `struct` cannot hold it) |
| `empty` | no column has a field, or `NAXIS1` is 0 |
| `width` | the fields' bytes do not sum to `NAXIS1`: the columns do not tile the row |
| `fields` | the leaf fields number more than 4096 (an `A` column has one, a descriptor two): past that, a `zarr.json` of a nested field per value is too long to be of use |
| `row_size` | `NAXIS1` is over the chunk limit `2^20`, which a row has to fit |

A tile-compressed image's table ([§3.3](#33-tile-compressed-images)) is not a table here.

<a id="type-fitsstructrowsarray"></a>**`FitsStructRowsArray`**, `<i>/rows/zarr.json` of rows as a
`struct`, present with no chunk when `NAXIS2` is 0: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[NAXIS2]` |
| `data_type` | object | required | `{"name": "struct", "configuration": {"fields": F}}`, `F` an object `{"name": name, "data_type": D}` per column with a field, in column order |
| `chunk_grid` | object | required | regular: contiguous values ([§13](#13-source-values-as-arrays)), the element a row, cut with the limit `2^20` |
| `fill_value` | object | required | the object of its fields' zeros, by name: `0` for an integer, `0.0` for a float, `[0.0, 0.0]` for a complex number, `""` for an `A` column's, and for a nested `struct` the object of its own |
| `codecs` | array of object | required | `[{"name": "bytes", "configuration": {"endian": "big"}}]`, or `[{"name": "bytes"}]` when every field is one byte |
| `dimension_names` | array of string | required | `["row"]` |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

### 4.2 Rows as bytes

<a id="type-fitsrowsarray"></a>**`FitsRowsArray`**, `<i>/rows/zarr.json` of an ASCII table's rows
or a binary table's that [stay bytes](#41-rows-as-a-struct), present with no chunk when
`NAXIS1 × NAXIS2` is 0: an [`ArrayDocument`](#type-arraydocument) with these
members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[NAXIS2, NAXIS1]` |
| `data_type` | string | required | `"uint8"` |
| `chunk_grid` | object | required | regular: contiguous values ([§13](#13-source-values-as-arrays)) cut with the limit `2^20` (whole rows) |
| `fill_value` | number | required | 0 |
| `codecs` | array of object | required | `[{"name": "bytes"}]` |
| `dimension_names` | array of string | required | `["row", "byte"]` |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

### 4.3 The heap

<a id="type-fitsheaparray"></a>**`FitsHeapArray`**, `<i>/heap/zarr.json`, present when
`H ≥ 1`, where `H = PCOUNT − (THEAP − NAXIS1 × NAXIS2)` is the heap's length: an
[`ArrayDocument`](#type-arraydocument) of the form
[bytes](#type-bytes), with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[H]` |
| `data_type` | string | required | `"uint8"` |
| `chunk_grid` | object | required | regular: cut as bytes (chunks of at most `2^24` bytes, [§13](#13-source-values-as-arrays)), the last chunk padded with zero bytes |
| `fill_value` | number | required | 0 |
| `codecs` | array of object | required | `[{"name": "bytes"}]` |
| `dimension_names` | array of string | required | `["byte"]` |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

The bytes between the rows and the heap, when `THEAP` leaves any, are in the
file's bytes ([§6](#6-the-sources-bytes)), not in an array.

## 5. Source metadata

### 5.1 The root

<a id="type-fitsroot"></a>**`FitsRoot`**, the root's source metadata `fits`, with its
members in this order:

| member | type | presence | value |
|---|---|---|---|
| `hdus` | array of [`FitsHdu`](#type-fitshdu) | required | one object per HDU, in file order |
| `cards` | [`FitsCards`](#type-fitscards) | required | the primary header's cards ([§5.3](#53-cards)) |
| `stream` | [`FitsStream`](#type-fitsstream) or null | required | `null`, or for a compressed file ([§2.1](#21-a-compressed-file)) its compression |

<a id="type-fitsstream"></a>**`FitsStream`**, a compressed file's compression, with its members in
this order:

| member | type | presence | value |
|---|---|---|---|
| `method` | string | required | `"gzip"` or `"bzip2"` |
| `size` | integer | required | the decoded file's bytes, which `offset` and `data_offset` index |

<a id="type-fitshdu"></a>**`FitsHdu`**, an HDU's row of the root's table, with its members in
this order:

| member | type | presence | value |
|---|---|---|---|
| `index` | integer | required | the HDU's number |
| `type` | string | required | `"primary"`, `"image"`, `"table"` or `"bintable"`: the primary, or the `XTENSION` value in lower case |
| `kind` | string | required | `"empty"`, `"image"` or `"table"` ([§2](#2-hdus-and-nodes)) |
| `name` | string or null | required | `EXTNAME`'s string, trailing spaces trimmed, or `null` |
| `version` | integer or null | required | `EXTVER`'s integer, or `null` |
| `bitpix` | integer | required | `BITPIX` |
| `naxis` | array of integer | required | `[NAXIS1, …, NAXISn]`, in FITS order |
| `pcount` | integer | required | `PCOUNT` (0 for the primary) |
| `gcount` | integer | required | `GCOUNT` (1 for the primary) |
| `offset` | integer | required | the HDU's first byte |
| `header_bytes` | integer | required | its header's blocks, in bytes |
| `data_offset` | integer | required | `data_offset` of [§9.3](#93-checks) |
| `data_bytes` | integer | required | `D` of [§9.3](#93-checks) |
| `compression` | [`FitsCompression`](#type-fitscompression) or null | required | `null`, or for a tile-compressed image ([§3.3](#33-tile-compressed-images)) its compression |

<a id="type-fitscompression"></a>**`FitsCompression`**, a tile-compressed image's
compression: the codec's values ([`FitsTilesConfiguration`](#type-fitstilesconfiguration)),
with its members in this order:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | the codec's `compression` |
| `parameters` | [`FitsTileParameters`](#type-fitstileparameters) | required | the codec's `parameters` |
| `zbitpix` | integer | required | the codec's `zbitpix` |
| `tile` | array of integer | required | the codec's `tile_shape`, in the array's order |
| `quantize` | string | required | the codec's `quantize` |
| `dither_seed` | integer or null | required | `ZDITHER0`, or `null` when the header has none (the codec's `dither_seed` is then 0) |
| `zblank` | integer or null | required | the header's `ZBLANK`, or `null` |
| `tiles` | integer | required | the tile count |

### 5.2 An HDU's node

Each HDU's node (the array of an image, the group of a table or of an empty
HDU) has the source metadata `fits`:

<a id="type-fitsnode"></a>**`FitsNode`**, an HDU's node's source metadata `fits`, with its
members in this order:

| member | type | presence | value |
|---|---|---|---|
| `index` | integer | required | the HDU's number |
| `cards` | [`FitsCards`](#type-fitscards) | required | the HDU's header's cards ([§5.3](#53-cards)) |
| `bscale` | number, [`Integer`](#type-integer) or null | optional | for an image: `BSCALE`, the card's number (an integer card's exact, whatever its magnitude), or `null` when absent or not a number |
| `bzero` | number, [`Integer`](#type-integer) or null | optional | for an image: `BZERO`, likewise |
| `blank` | number, [`Integer`](#type-integer) or null | optional | for an image: `BLANK`, likewise |
| `bunit` | string or null | optional | for an image: `BUNIT`, the card's string, or `null` |
| `columns` | array of [`FitsColumn`](#type-fitscolumn) | optional | for a table: one object per column `n` of `1 … TFIELDS` |
| `not_struct` | string or null | optional | for a table: `null` when `rows` is a `struct`, else why it is bytes ([§4.1](#41-rows-as-a-struct)) |

<a id="type-fitscolumn"></a>**`FitsColumn`**, column `n` of a table, each member the card's
string or number, or `null` when absent or not of the member's type (`null`, `TNULLn`, takes
either: a string in an ASCII table, an integer in a binary one):

| member | type | presence | value |
|---|---|---|---|
| `name` | string or null | required | `TTYPEn` |
| `form` | string | required | `TFORMn`, trailing spaces trimmed |
| `unit` | string or null | required | `TUNITn` |
| `dim` | string or null | required | `TDIMn` |
| `scale` | number, [`Integer`](#type-integer) or null | required | `TSCALn` |
| `zero` | number, [`Integer`](#type-integer) or null | required | `TZEROn` |
| `null` | string, number, [`Integer`](#type-integer) or null | required | `TNULLn`: an integer in a binary table, a string in an ASCII table |
| `disp` | string or null | required | `TDISPn` |
| `bcol` | number, [`Integer`](#type-integer) or null | required | `TBCOLn` |
| `field` | string or null | required | the name of the column's field in `rows`; `null` when the column has none or `rows` is bytes ([§4.1](#41-rows-as-a-struct)) |

### 5.3 Cards

<a id="type-fitscards"></a>**`FitsCards`**, a header's cards: an array of
[`FitsCard`](#type-fitscard)s, `[keyword, value, comment]` triples, one per card in header
order, the `END` card not included, duplicates kept; or `null` (**Budget**, below).

<a id="type-fitscard"></a>**`FitsCard`**, a card: an array of three items, in this order:

| member | type | presence | value |
|---|---|---|---|
| `keyword` (item 0) | string | required | bytes 0–7 of the card as text, trailing spaces trimmed; for an ESO `HIERARCH` card (keyword `HIERARCH` without a value indicator at bytes 8–9), the text between `HIERARCH ` and the `=`, trimmed, as written (`"ESO INS OPTI-3 ID"`) |
| `value` (item 1) | string, boolean, number, array of number, [`FitsValueText`](#type-fitsvaluetext) or null | required | for a card with a value indicator (`= ` at bytes 8–9), its value field (bytes 10–79) read as the standard says (the table below); `null` for an orphan `CONTINUE`, a `COMMENT`, `HISTORY` or blank card, and any card without a value indicator (below) |
| `comment` (item 2) | string or null | required | the text after the `/` that follows the value, trimmed, or `null` when there is none; for a card without a value indicator, bytes 8–79, trailing spaces trimmed (a `COMMENT` or `HISTORY` card's text, its leading spaces kept) |

A value field's JSON value:

| value field | JSON value |
|---|---|
| a string in single quotes | a JSON string, with doubled quotes undoubled and trailing spaces trimmed |
| `T` or `F` | `true` or `false` |
| an integer (an optional sign and digits) | a JSON integer, exact whatever its magnitude ([`Integer`](#type-integer)) |
| a real | its binary64 value (a `D` exponent read as `E`); `{"text": t}` when that value is not finite (it overflows binary64) |
| a complex `(r, i)` | `[r, i]` |
| nothing | `null` |
| any other value text `t` | `{"text": t}`, a [`FitsValueText`](#type-fitsvaluetext) |

A string ending in `&` followed by `CONTINUE` cards (bytes 8–9 spaces, a string value) is one
card whose string is the pieces joined without their `&`, the comments of the pieces joined
with a space; an orphan `CONTINUE`, `COMMENT`, `HISTORY` and blank cards, and any card without
a value indicator, have the value `null`.

<a id="type-fitsvaluetext"></a>**`FitsValueText`**, a value the standard does not define:

| member | type | presence | value |
|---|---|---|---|
| `text` | string | required | `t`, the value text |

**Budget.** `cards` is the array when its JSON text is at most 65536 bytes,
and `null` otherwise (a header of several hundred cards); the header's
bytes are in the file's in any case ([§6](#6-the-sources-bytes)).

## 6. The source's bytes

Everything the file holds is in its bytes, which the hierarchy references at `refkv_source/file`
([§14](#14-the-sources-bytes)): a compressed file's
([§2.1](#21-a-compressed-file)) are the compressed file's.

## 7. Example

The fixture `formats/fits/fixtures/fits_mef_sci_err_dq.fits` has an HST-shaped
layout: an empty primary, then `SCI`, `ERR` and `DQ` for each of two chips
(`EXTVER` 1 and 2), each a `6 × 5` image, float32 but for `DQ` (int16),
seven HDUs of one header block and one data block each. Its hierarchy is the
root group, whose `refkv_zarrified.fits.hdus` begins

```json
[{"index": 0, "type": "primary", "kind": "empty", "name": null, "version": null, "bitpix": 8, "naxis": [],
  "pcount": 0, "gcount": 1, "offset": 0, "header_bytes": 2880, "data_offset": 2880, "data_bytes": 0,
  "compression": null},
 {"index": 1, "type": "image", "kind": "image", "name": "SCI", "version": 1, "bitpix": -32, "naxis": [6, 5],
  "pcount": 0, "gcount": 1, "offset": 2880, "header_bytes": 2880, "data_offset": 5760, "data_bytes": 120,
  "compression": null}, ...]
```

and whose `cards` are the primary's seven; the group `0` (empty, with those
cards again); the arrays `1` to `6`, each of shape `[5, 6]`, dimension names
`["axis2", "axis1"]`, one chunk `[5, 6]`, with `1/c/0/0` the range `(5760,
120)` of source 0 and `3/c/0/0` (`DQ,1`, int16) the range `(17280, 60)`;
and `refkv_source/file`, the file whole. The array `1` declares the convention with
`{"index": 1, "cards": [...], "bscale": null, "bzero": null, "blank": null,
"bunit": "ELECTRONS"}`.

The fixture `fits_bintable_heap.fits` holds a binary table `VLA` of 3 rows
of 12 bytes (a `PI()` descriptor column and a `2I` column) and an 8-byte
heap. Its node `1` is a group with the arrays `1/rows` (`[3]`, a `struct` of the
fields `var`, `{"n": int32, "o": int32}`, and `xyz`, `{"0": int16, "1": int16}`, the
chunk `1/rows/c/0` the range `(5760, 36)`) and `1/heap` (`[8]`, the chunk
`1/heap/c/0` the range `(5796, 8)`), and the group's `columns` are
`[{"name": "var", "form": "PI(3)", ..., "field": "var"}, {"name": "xyz", "form": "2I", ..., "field": "xyz"}]`.

## 8. What the layout does not express

This section is informative. The layout keeps everything in the file but
gives some of it no Zarr expression:

- **World coordinates.** The WCS cards (`CTYPEn`, `CRPIXn`, `CRVALn`, `CDi_j`
  or `PCi_j` and `CDELTn`, `CUNITn`, alternates `A`–`Z`, `SIP`, `TPV` and
  lookup distortions) are kept as cards, not interpreted: placing a pixel on
  the sky is a library's job (astropy.wcs, wcslib), and the hierarchy has no
  OME-NGFF coordinate metadata.
- **Value scaling.** `BSCALE`, `BZERO` and `BLANK` are recorded, not applied
  ([§3.2](#32-value-scaling)).
- **Table columns.** A column is a field of its table's `struct`, not an array
  of its own, since its values are strided through the rows ([§4](#4-tables)); a
  reader of one column reads whole rows. ASCII tables, and the binary tables
  [§4.1](#41-rows-as-a-struct) leaves as bytes, are described and not decoded.
- **Variable-length columns.** A `P` or `Q` column's values are bytes of the
  heap, by the descriptor in its row ([§4.1](#41-rows-as-a-struct)).
- **Checksums.** `CHECKSUM` and `DATASUM` are cards; nothing verifies them.
- **ASDF and JSON trees** (JWST's `ASDF` extension, Rubin's JSON HDU) are
  the bytes of a one-row table.
- **Random groups** and **tile-compressed tables** are rejected.
- **Partial reads of a compressed file.** Any read decodes the whole stream
  ([§2.1](#21-a-compressed-file)).

# Part 2. The profile

## 9. FITS profile

### 9.1 Choosing the profile

The input is a FITS file, which its **signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the
precedence of [formats/fits/profile.json](../../formats/fits/profile.json)) chose, one of:

- bytes 0–8 of `H` are `SIMPLE  =` and byte 29 is `T` (the fixed-format logical of the standard's
  first card);
- `H` begins a gzip member (`1F 8B 08`), and the bytes it decodes to begin as the first case says;
- `H` begins a bzip2 stream at its first block (`BZh`, a digit from 1 to 9, then the block's
  magic number `31 41 59 26 53 59`). A block decodes only whole, so `H` cannot say more: a bzip2 file of
  anything else is rejected once read ([§9.3](#93-checks)), as not a FITS file.

A file whose first card is `SIMPLE = F` (a non-conforming file) and a file whose first card is
`XTENSION` (an extension written alone), compressed or not, match no profile's signature and are
rejected.

### 9.2 Reading

The profile reads headers and the main tables of tile-compressed images,
never data, but for a compressed file. A compressed file is read whole, in one range, and decoded twice, as its
decoded size is needed before the first header, and the file holds the decoded file's size nowhere
it can be trusted (gzip's is modulo 2^32 and per member, bzip2 has none): once to its end, keeping
nothing, then along with the walk below, whose "file" is the decoded file, keeping only the
windows. The output depends on the stream's structure and the headers, not on a value of the data
([Structure only](../../spec/zarrify.md#12-input)). For each HDU in turn, from its first byte: a window of at most
2^16 bytes, extended by such windows until the header's `END` card is in
it; the bytes of the window past the header are the next HDU's first bytes
when they reach them. A header MUST end within 2^24 bytes of its first
byte, the budget `fits.max_header`, else the input is refused ([§9.3](#93-checks)). A tile-compressed
image's main table (`NAXIS1 × NAXIS2` bytes at its data offset, at most 2^26
bytes) is read in one range, requested with the next HDU's window when the
current window does not reach it.

### 9.3 Checks

The input is rejected unless all of these hold, checked in this order, HDU by
HDU, every check applying whatever the other cards hold. A rejection names
the HDU by its number. A check that names a budget, `fits.<name>`, a limit a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)), refuses as that budget: its message
starts `budget: ` and ends ` (limit "fits.<name>")`, and gives the limit's value where it gives one.

- **Compression:** a compressed file is at most 2^31 bytes, the budget `fits.max_stream`, since it
  is held while it is walked and any reader would hold it whole; it decodes to its end, and each
  gzip member's or bzip2 block's checksum holds. Nothing may follow its last member or stream.
- **File:** the file's size (a compressed file's decoded size, as in every check below) is at
  least 2880; a file that does not begin with `SIMPLE  =` and a `T` at byte 29 is not a FITS file.
- **Header:** every card scanned, up to and including `END`, is 80 bytes of
  printable ASCII (bytes 32–126); an `END` card is found within the lesser
  of the file's remaining bytes and 2^24, the budget `fits.max_header` where the remaining bytes
  hold more whole cards than 2^24 does (`HDU <i>: no END card in the <n> bytes from <offset>`).
- **Mandatory cards**, at these positions, each with the keyword the
  standard requires there and an integer value where one is required
  (`'sixteen'` as a `BITPIX` is rejected): card 0 `SIMPLE` (the primary) or
  `XTENSION`; 1 `BITPIX`, in {8, 16, 32, 64, −32, −64}; 2 `NAXIS`, in
  0 … 999; 3 to `2 + NAXIS`: `NAXIS1` … `NAXISn`, each at least 0; for an
  extension, then `PCOUNT` (at least 0) and `GCOUNT` (at least 1). An
  extension's `XTENSION` is `IMAGE`, `TABLE` or `BINTABLE` (trailing spaces
  trimmed); any other is rejected and named. A card `GROUPS = T` (random
  groups) is rejected.
- **Data size:** `D = |BITPIX| / 8 × GCOUNT × (PCOUNT + NAXIS1 × … ×
  NAXISn)` computed exactly (0 when `NAXIS = 0`, with `PCOUNT = 0` and
  `GCOUNT = 1` for the primary) is at most 2^53 − 1, and `data_offset + D`
  is at most the file's size, where `data_offset` is the HDU's first byte
  plus its header's blocks. The data's padding MAY be short (a truncated
  final block); the next HDU, if any, starts at the next block boundary.
- **Tables** (`TABLE` and `BINTABLE`): after `GCOUNT`, the card `TFIELDS`,
  an integer in 0 … 999; `BITPIX` is 8 and `NAXIS` is 2 (named in the
  rejection with the extension's type); a card `TFORMn` exists for each `n`
  in `1 … TFIELDS`; `THEAP` (an integer when present; `NAXIS1 × NAXIS2`
  when absent) is at least `NAXIS1 × NAXIS2` and at most `NAXIS1 × NAXIS2 +
  PCOUNT`; a card `ZTABLE = T` (a tile-compressed table) is rejected.
- **Tile-compressed images** (`BINTABLE` with `ZIMAGE = T`), in this order:
  the file is not compressed ([§2.1](#21-a-compressed-file)); the table is at most 2^26 bytes, the budget `fits.max_table`; `ZCMPTYPE` is `RICE_1`, `RICE_ONE`,
  `GZIP_1`, `GZIP_2` or `NOCOMPRESS` (`HCOMPRESS_1` and `PLIO_1` are
  rejected and named; any other is rejected); `ZBITPIX` is a `BITPIX` value;
  `ZNAXIS` in 1 … 999; each `ZNAXISn` at least 0 and `ZTILEn` (defaulted)
  in `1 … ZNAXISn` (1 when `ZNAXISn` is 0); for `RICE_1`, `BLOCKSIZE` is 16
  or 32 and `BYTEPIX` 1, 2 or 4; `ZQUANTIZ` (when present) is `NO_DITHER`,
  `SUBTRACTIVE_DITHER_1` or `SUBTRACTIVE_DITHER_2`, and a dither has
  `ZDITHER0` in 1 … 10000; every column is `COMPRESSED_DATA` (`1PB` or
  `1QB`), `GZIP_COMPRESSED_DATA` (`1PB` or `1QB`), `ZSCALE` (`1D`), `ZZERO`
  (`1D`) or `ZBLANK` (`1J`) with that `TFORM` (`UNCOMPRESSED_DATA` and
  `NULL_PIXEL_MASK` are rejected and named; any other column is rejected);
  `COMPRESSED_DATA` is a column, and `ZSCALE` and `ZZERO` both or neither;
  the row count is the tile count. Then, from the table: no tile has both
  descriptors non-null; each tile's stream lies within the heap; the
  present tiles are in storage order in the heap (a tile starting before
  the previous present tile ends is rejected). Every integer card named
  here is an integer.
- **Count:** at most 65536 HDUs, the budget `fits.max_hdus` (`more than 65536 HDUs`).

After an HDU, if the next block boundary is within the file and the file
has at least 80 bytes from it that begin `XTENSION=`, they start the next
HDU; otherwise the remaining bytes are special records, never read, and the walk ends. No
other card is checked: the values the layout uses change the output only as
the convention says, and never reject the input.

### 9.4 Chunks

An image's data is `D` contiguous bytes at `data_offset`, `NAXIS1` varying
fastest: the array `V` of [the convention §3.1](#31-the-array), row-major
at that offset. Every chunk of the array is present. The chunk with coords
`c`, at `<i>/c/<coords>`, is the chunk of `V` with those coords, referenced
as [§13](#13-source-values-as-arrays) references
a chunk of contiguous values with the chunk limit `2^20`: one range of
source 0, followed for an edge chunk by its zero padding. Where
[§13](#13-source-values-as-arrays) makes that padding a literal range, it is instead the range
`(1, 0, p)` of the output's **zero data source**
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), `p` the padding's
bytes. Where [§13](#13-source-values-as-arrays) copies the chunk (when its reference, with the
padding as a literal range, would not fit in a payload), the chunk is
copied, with its padding. A table's `rows` are cut the same way, with an
element of one byte and rows as the array's rows; its `heap` as bytes,
the last chunk's padding a range of the zero data source too. The zero data
source holds as many zero bytes as the most padding any reference of the
output holds, over all its arrays.

<a id="type-fitschunk"></a>**`FitsChunk`**, the chunk of `V` (an image's data, or a table's
rows) that starts `o` bytes into it and holds `l` of its bytes, padded with `p` zero bytes
(by [§13](#13-source-values-as-arrays), for the chunk at
`(i_0, …, i_{a−1}, q, 0, …, 0)`, `o` is the offset it gives the chunk's bytes, `l = m × s_a`
and `p = (c − m) × s_a`, which is 0 but for an edge chunk along the cut axis):

| part | range | presence | value |
|---|---|---|---|
| the values | source range `(0, data_offset + o, l)` | required | the chunk's bytes in the file |
| the padding | source range `(1, 0, p)` | optional | when `p > 0`: the first `p` bytes of the zero data source |

Where [§13](#13-source-values-as-arrays) copies the chunk, it is
instead `bytes`: the `l` bytes and the `p` zero bytes.

<a id="type-fitsheapchunk"></a>**`FitsHeapChunk`**, the chunk `k` of a table's heap, cut as
bytes: with `c` the heap's chunk size, `h` the heap's first byte (`data_offset + THEAP`) and
`m = min(c, H − k × c)` the chunk's bytes of the heap:

| part | range | presence | value |
|---|---|---|---|
| the heap's bytes | source range `(0, h + k × c, m)` | required | the chunk's bytes in the file |
| the padding | source range `(1, 0, c − m)` | optional | for the last chunk, when `m < c`: the first `c − m` bytes of the zero data source |

A tile-compressed image's chunk ([the convention §3.3](#33-tile-compressed-images))
is referenced as its prefix, a literal range, followed by its tiles'
streams: one range of source 0 from the first present tile's start to the
last's end when every present tile starts where the one before it ends
(as `fpack` and astropy write them), else one range per present tile, in
storage order. The prefix is built from the main table's rows.

<a id="type-fitstiledchunk"></a>**`FitsTiledChunk`**, a chunk of a tile-compressed image with
at least one present tile:

| part | range | presence | value |
|---|---|---|---|
| the prefix | a literal range | required | the chunk's [`FitsTilesPrefix`](#type-fitstilesprefix) |
| the streams | source range `(0, s, e − s)` | optional | when every present tile starts where the one before it ends: `s` the first present tile's start, `e` the last's end |
| a stream | source range `(0, o_t, n_t)` | optional | otherwise, one per present tile `t`, in storage order: `o_t` its stream's start in the file, `n_t` its length |

<a id="type-fitsstreamchunk"></a>**`FitsStreamChunk`**, in a compressed file, the one chunk of
an array with data, its coordinates all 0, whichever array of the file ([§2.1](#21-a-compressed-file)); an
array with no data has no chunk:

| part | range | presence | value |
|---|---|---|---|
| the file | source range `(0, 0, Z)` | required | `Z` the file's size |

The array's chunk shape is its shape, and it has the codecs of
[§2.1](#21-a-compressed-file). The array's data type, shape and dimension names do not change.

The ranges lie within the file (by the data size check). The output's source table
is source 0, followed by the zero data source when a reference is padded;
it has no other data source. The archive has no other
entries than the root's and the nodes' `zarr.json`, the arrays' chunks and
the reference to the file's bytes ([the convention §6](#6-the-sources-bytes)).

### 9.5 Summary

This section is informative. Both implementations print a one-line JSON
summary, with these members:

| member | value |
|---|---|
| `hdus` | the count of HDUs |
| `kinds` | the count of each kind |
| `arrays` | each array's `path`, `shape`, `dataType` and `chunkShape`, and a tile-compressed image's `compression` (the codec's) |
| `chunks` | the number of the arrays' chunks, in all |
| `cards` | the headers' cards in all |
| `tables` | the table HDUs |
| `stream` | a compressed file's `method`, else `null` |

### 9.6 The description

This section is not part of the convention: nothing it specifies is written in an output. A FITS
parser returns, beside the IR, a **description** of the file: what it found of the source, for a
projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). It holds none of an output's
decisions: no Zarr data type, no struct of a table's rows, no chunk of a tile-compressed image.
It is a JSON object with these members:

| member | value |
|---|---|
| `hdus` | each HDU, in the file's order |
| `stream` | a compressed file's ([§2.1](#21-a-compressed-file)) only: `method`, `gzip` or `bzip2`; `length`, the file's bytes; `size`, the bytes it decodes to |

and an entry of `hdus` has these:

| member | value |
|---|---|
| `index`, `type`, `kind`, `name`, `version`, `bitpix`, `naxis`, `pcount`, `gcount`, `offset`, `header_bytes`, `data_offset`, `data_bytes` | as the root's table of HDUs gives them ([§5.1](#51-the-root)); in a compressed file, offsets in what it decodes to |
| `cards` | the number of its header's cards before `END` |
| `pad` | the bytes of the fill after its data, to the end of its last 2880-byte block |
| `table` | a table's (`TABLE`, `BINTABLE`, and a tile-compressed image's table), else null: `tfields`; `tform`, each column's `TFORMn`; `row_bytes` and `rows`, `NAXIS1` and `NAXIS2`; `theap`; `gap`, the bytes between the rows and the heap; `heap`, the heap's bytes |
| `compression` | a tile-compressed image's ([§3.3](#33-tile-compressed-images)), else null: `type`, its `ZCMPTYPE`; `parameters`, its `BLOCKSIZE` and `BYTEPIX`; `zbitpix`; `shape` and `tile`, its `ZNAXISn` and `ZTILEn`, the slowest axis first; `quantize` and `dither_seed`; `zblank`, its `ZBLANK` card's value; `columns`, the offsets in a row of its `COMPRESSED_DATA` and `GZIP_COMPRESSED_DATA` descriptors (with `q`, whether a descriptor is 64-bit) and of its `ZSCALE`, `ZZERO` and `ZBLANK` columns; `row_bytes` and `rows`; `tiles`, the tiles its table describes, and `present`, those that hold data |
| `elements` | the ids of its IR elements ([formats/fits/source-model.md](source-model.md)) by name: `header`, and, as it has them, `data`, `table`, `gap`, `rows`, `heap` and `pad` |

The `header` element keys the HDU's stored arrays where the HDU has an axis. The projection
reads an image's data type from `bitpix` ([§3.1](#31-the-array)), a binary table's struct from
its header's `TFORMn` and `TTYPEn` ([§4.1](#41-rows-as-a-struct)), and a tile-compressed image's
data type and chunks from `zbitpix`, `shape` and `tile` ([§3.3](#33-tile-compressed-images),
[§9.4](#94-chunks)).

The parser still makes a decision of the output: the elements of a tile-compressed image's heap
(`hdus/<i>/heap/<j>`) are its chunks ([§9.4](#94-chunks)), one per chunk that holds a tile, and
the IR's `data` element's form names its Zarr data type
([formats/fits/source-model.md](source-model.md)).

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 10. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in this
convention, every HDU's node ([§1](#1-declaration)). A node that declares it has, in its
attributes, the members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on an HDU's node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "fits", "version": N, "source": {"url": "<U>", "size": Z}, "fits": S}
```

and on any other node `{"fits": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§5](#5-source-metadata) specifies: what the file's
headers hold for that node, translated by [§12](#12-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"fits"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"fits"` | [`FitsRoot`](#type-fitsroot) | required | `S`, the root's source metadata ([§5.1](#51-the-root)) |

<a id="type-nodeproperty"></a>**`NodeProperty`**, an HDU's node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"fits"` | [`FitsNode`](#type-fitsnode) | required | `S`, the HDU's source metadata ([§5.2](#52-an-hdus-node)) |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the file |
| `size` | integer | required | `Z`, the file's size in bytes (a compressed file's, not the decoded file's), after `url` ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§14](#14-the-sources-bytes)) |

There are no other members. The property holds no time and nothing about the program that made
the hierarchy, so that two conforming producers make equivalent hierarchies from the same source. A
separate convention records the program, on the root only: [spec/provenance.md](../../spec/provenance.md),
whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else; that layout is what a producer of the format
writes. A reader ignores the members it does not know, and the convention's JSON Schema accepts them
without checking them.

**The source metadata node.** The group `refkv_source`, a child of the root, would hold the
source's metadata that grows with the data and the source's values kept as arrays
([§13](#13-source-values-as-arrays)). This convention keeps neither there (a table's `rows` and
`heap` are in its HDU's group, [§4](#4-tables)), so the node's `zarr.json`, which exists only when
it has source metadata or arrays, does not exist. The references to the source's bytes are under
it, as keys that are not nodes ([§14](#14-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where the convention places them. FITS's hierarchy has no
OME-NGFF metadata ([Part 1](#part-1-the-convention)), so the only such member is:

| member | defined by | on |
|---|---|---|
| `zarr_conventions` | [`Declaration`](#type-declaration) | the nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 11. Arrays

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

with no other members, and the values its type gives ([`FitsImageArray`](#type-fitsimagearray),
[`FitsTiledArray`](#type-fitstiledarray), [`FitsStructRowsArray`](#type-fitsstructrowsarray),
[`FitsRowsArray`](#type-fitsrowsarray), [`FitsHeapArray`](#type-fitsheaparray)). Chunk keys are
`<array path>/c/<i0>/<i1>/...`. A chunk whose data the file does not contain has no entry (it reads
as the fill value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string or object | required | a Zarr v3 data type, which the array's type gives: by `BITPIX` or `ZBITPIX` ([§3.1](#31-the-array)), a `struct` ([§4.1](#41-rows-as-a-struct)) or `uint8` |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or object | required | `0`, but for a table's rows as a `struct`, the object of its fields' zeros ([§4.1](#41-rows-as-a-struct)) |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order: `axis<n>` for an image's FITS axis `n` ([§3.1](#31-the-array)), `["row"]` or `["row", "byte"]` for a table's rows, `["byte"]` for its heap |
| `attributes` | object | required | a [`Declaration`](#type-declaration) with the HDU's source metadata on an image's array ([§10](#10-attributes)); `{}` on a table's `rows` and `heap` ([§1](#1-declaration)) |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json` (the root's, an empty
HDU's, a table's):

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | a [`Declaration`](#type-declaration) ([§10](#10-attributes)) |

The array types of [§3](#3-images) and [§4](#4-tables) are named after this one, by the members
they give; the members they do not name are as here.

**Codecs.** An array's `codecs` are those its type gives:

| codecs | when |
|---|---|
| `[{"name": "bytes"}]` (no `configuration`) | an array of a 1-byte data type, or of rows whose fields are all one byte ([§3.1](#31-the-array), [§4](#4-tables)) |
| `[{"name": "bytes", "configuration": {"endian": "big"}}]` | an array of a larger data type: FITS data are big-endian |
| `[{"name": "refkv.fits_tiles", "configuration": C}]` | a tile-compressed image ([§3.3](#33-tile-compressed-images)) |
| the `bytes` codec above, then `{"name": "refkv.skip", "configuration": {"length": k, "keep": n}}`, then `{"name": "gzip", "configuration": {"level": 1}}` or `{"name": "numcodecs.bz2", "configuration": {"level": 1}}`, in that order in `codecs` (decoding runs the other way: decompress, keep the array's bytes, then read them) | an array with data in a compressed file ([§2.1](#21-a-compressed-file)) |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own (and its names for numcodecs' codecs), or refkv's own, which are named
`refkv.<codec>`:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `gzip` | zarr-python | zarr-python |  |
| `numcodecs.bz2` | zarr-python | zarr-python |  |
| `refkv.fits_tiles` | refkv | refkv | [§3.3](#33-tile-compressed-images) |
| `refkv.skip` | refkv | refkv | [npy §4.4](../npy/spec.md#44-the-refkvskip-codec) |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says (no other codec decodes a chunk of a tile-compressed image's tiles behind its prefix, nor keeps
an array's bytes of a decoded file). refkv's Python package provides its own codecs to zarr-python
through the `zarr.codecs` entry points.

## 12. Source metadata as JSON

[§5](#5-source-metadata) lists, for each node, the file's fields and how each becomes a member of
`S`. Unless it says otherwise:

- **Names.** A field's member is named as [§5](#5-source-metadata)'s tables name it, and members
  appear in the order they list them. A field the source does not have is absent (not `null`),
  unless [§5](#5-source-metadata) gives it `null` (a card a header does not have). The order of an
  object's members is not significant: producers compare JSON values
  ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)), and a JavaScript producer
  cannot keep integer-like names in place.
- **Values** become JSON by their kind, as the table says; this document names these types in its
  own tables:

  | kind of value | type | JSON |
  |---|---|---|
  | an integer | <a id="type-integer"></a>`Integer` | a JSON integer (an optional `-` and decimal digits, without a fraction or an exponent) of its exact value, whatever its magnitude |
  | an array of values | `array of T` | an array, in order |

Producers compare these as JSON values: numbers by their values (an integer exactly, every digit),
strings by their characters ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).

An `Integer` past 2^53 − 1 in magnitude has more digits than a binary64 value holds, so a consumer
that needs its exact value parses integers as big integers. In JavaScript, `JSON.parse` with a
reviver that turns into a `BigInt` only a number whose source text (`context.source`) matches
`^-?(0|[1-9][0-9]*)$` and that lies outside −(2^53 − 1) to 2^53 − 1 (any other number, one with a
fraction or an exponent among them, stays a binary64); an engine whose `JSON.parse` gives a reviver
no source text needs a lossless JSON parser instead. Python's `json` module reads every integer
exactly. This convention reads integers from decimal text, a card's value ([§5.3](#53-cards)),
within the range the FITS Standard declares for the value, or, where it declares none, within the
range the convention says: an integer outside that range is no value of the format, and the
convention reads it as it reads text that is not a number. The FITS Standard declares no range for
an integer card's value, and the convention's is every integer: [§5.3](#53-cards) reads one
exactly, whatever its magnitude.

## 13. Source values as arrays

This convention keeps none of the source's values as arrays of the source metadata node. Its arrays
take two of the forms of source values as arrays:

| form | node | data type | shape | dimension names | chunk shape |
|---|---|---|---|---|---|
| <a id="type-bytes"></a>bytes | array | `uint8` | `[n]`, `n ≥ 1` | `["byte"]` | `[ceil(n / k)]`, `k = ceil(n / 2^24)` |
| <a id="type-contiguous"></a>contiguous values | array | its values' | `S` | the convention's | cut as below |

An image's data ([§3.1](#31-the-array)) and a table's rows ([§4.1](#41-rows-as-a-struct),
[§4.2](#42-rows-as-bytes)) are contiguous values, cut with the chunk limit 2^20 bytes; a table's
heap ([§4.3](#43-the-heap)) is bytes.

- **Bytes** (a value the convention does not decode) are a 1-D `uint8` array, dimension `byte`, of
  the value's length `n` (at least 1). With `k = ceil(n / 2^24)` chunks of `ceil(n / k)` bytes each,
  the last chunk is padded with zero bytes: Zarr stores edge chunks whole.
- **Contiguous values** (an array of shape `S`, of rank `r`, whose elements of `e` bytes the source
  holds contiguously in row-major order, as rows of numbers or of fixed-size records) are cut so
  that no chunk holds more than the chunk limit and none lies outside the array. With
  `s_j = e × S[j+1] × … × S[r−1]`, the bytes of one index along axis `j`, and `L` the chunk limit,
  an axis `j` with `s_j ≤ L` and `n = S[j]` is cut into `k = ceil(n / floor(L / s_j))` chunks, or
  rather, among the counts `q = k`, …, `min(2k, n)` (each with chunks of `c = ceil(n / q)` indices
  and the edge padding `(ceil(n / c) × c − n) × s_j` bytes), the first whose padding is at most 1024
  bytes, or, if none is, the one with the least padding (the first of equals), when that padding is
  at most 64512 bytes (2^16 − 2^10) and, times the number of edge chunks (`S[0] × … × S[j−1]`), at
  most 2^20 bytes or 1/64 of the array's bytes (`floor(e × S[0] × … × S[r−1] / 64)`), whichever is
  larger. The cut axis `a` is the first `j` with `s_j ≤ L` (`e` is at most `L`) that some such count
  fits, or the last axis, with `k` chunks, if none does. The chunk shape is 1 along the axes before
  `a`, `c` along `a` and `S[j]` along those after, and the grid has `ceil(n / c)` chunks along `a`.
  The chunk at `(i_0, …, i_{a−1}, q, 0, …, 0)` is the `m × s_a` bytes, `m = min(c, n − q × c)`,
  that start `((… (i_0 × S[1] + i_1) × … ) × S[a−1] + i_{a−1}) × n × s_a + q × c × s_a` bytes into
  the values; when `m < c` it is padded with `(c − m) × s_a` zero bytes, a literal of the reference
  when the reference fits in a payload ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and
  otherwise the chunk is copied with its padding. (A profile may name that literal's bytes as a
  range of its zero data source instead, as [spec/zarrify.md §1.2](../../spec/zarrify.md#12-input) allows,
  and this one does, [§9.4](#94-chunks): the chunk is copied all the same when the reference, with
  the literal, would not fit.) An array of rank 0 is one chunk; an array with a size of 0 has no
  chunks, and the chunk shape `max(1, S[j])`.

What each chunk holds is these bytes. A producer references them in the source where it can, and
copies them where it must: when the values are scattered, or when the convention reorders them.

## 14. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by the FITS Standard. A
FITS source is a file ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), a compressed file
([§2.1](#21-a-compressed-file)) among them, whose bytes are then the compressed ones: the entry
`refkv_source/file` is a reference whose single range is `(0, 0, Z)`, the whole file, `Z` its size,
and the root's [`Source`](#type-source) has the member `size`, `Z`. There is no such entry when `Z`
is 0.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/file` | object | the reference `(0, 0, Z)` | the file's bytes, whole; present when `Z` is not 0 |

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

These entries are references, not nodes. A node of the presented hierarchy at `refkv_source` or
below it would reject the input; this convention presents none there, since every HDU's node is at
its number ([§2](#2-hdus-and-nodes)).
