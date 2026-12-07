# CZI

The Zarr layout of a Zeiss CZI file (the ZISRAW container, file version 1),
and the translation of its segments into Zarr arrays and JSON. The rules every refkv convention
may follow that this one follows are stated for it in
[Part 3](#part-3-the-conventions-general-rules). How refkv produces this layout as a reference store
is the CZI profile, [Part 2](#part-2-the-profile) below, cited as
"the profile §n".

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `7a0733c7-d4be-4482-a64f-6904d9354ea5` ·
Schema: [schema.json](schema.json)

Changes: [changes/czi/](changes/), one file per change.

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

For CZI, the two requirements above mean: every segment the file holds (subblocks
with their data, metadata and attachments, the metadata XML, attachments,
deleted and unreferenced segments, and bytes after the last segment) can be
rebuilt from the hierarchy, byte for byte (it references the source's bytes, [§13](#13-the-sources-bytes));
and no document grows with the number of subblocks, segments or channels
beyond the stated limits: the documents that one subblock adds (a tile
array's, [§4.4](#44-tiles)) are of a bounded size, and every value that grows with the
file is in an array, referenced where the file holds it.

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)), a
bioformats2raw collection ([§10](#10-images), whose
[entries](#table-collection) these rows refine) of the series' images, with
the tile arrays beside it:

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`CollectionRoot`](#type-collectionroot) | the root ([§4.1](#41-the-hierarchy)) |
| `zarr.json#/attributes/ome` | attribute | `{"version": "0.5", "bioformats2raw.layout": 3}` | when some series has an image ([§3.5](#35-regular-levels)); absent when none has (no subblock, or every placed subblock a tile, or none placed), and then there is no `OME` group |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"czi"`, `version` the convention's version, `source.url` the file's URL (the named file's, for an input read as a store, [§7.9](#79-several-files)), `source.size` a file input's size |
| `zarr.json#/attributes/refkv_zarrified/czi` | attribute | [`CziRoot`](#type-cziroot) | the root's source metadata, the file header ([§5.1](#51-the-root)) |
| `OME/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`SeriesGroup`](#type-seriesgroup) | when some series has an image: `series` `"0"`, `"1"`, ..., one per image |
| `<k>/zarr.json` | group | [`ImageGroup`](#type-imagegroup) | image `k` ([§4.2](#42-images)) |
| `<k>/zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | `M`: one dataset per level, with `name`, axes, scales, translations and `omero` as [§4.2](#42-images) and [§4.3](#43-image-arrays) say |
| `<k>/zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration), when the image's series key has a dimension |
| `<k>/zarr.json#/attributes/refkv_zarrified` | attribute | [`NodeProperty`](#type-nodeproperty) | when the image's series key has a dimension |
| `<k>/zarr.json#/attributes/refkv_zarrified/czi` | attribute | [`CziImage`](#type-cziimage) | the image's source metadata ([§4.2](#42-images)) |
| `<k>/<d>/zarr.json` | array | [`CziLevelArray`](#type-czilevelarray) | level `d` of image `k` ([§4.3](#43-image-arrays)); attributes `{}` |
| `<k>/<d>/c/<coords>` | chunk | [`CziChunk`](#type-czichunk) | a placed subblock of the level, or a band of it ([§4.3](#43-image-arrays)); a cell without a subblock has no chunk |
| `tiles/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes `{}` | when there is a tile ([§4.4](#44-tiles)) |
| `tiles/<n>/zarr.json` | array | [`CziTileArray`](#type-czitilearray) | tile array `n`: a copy of a tile position ([§4.4](#44-tiles)) |
| `tiles/<n>/zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration); every tile array declares the convention |
| `tiles/<n>/zarr.json#/attributes/refkv_zarrified` | attribute | [`NodeProperty`](#type-nodeproperty) | |
| `tiles/<n>/zarr.json#/attributes/refkv_zarrified/czi` | attribute | [`CziTile`](#type-czitile) | the tile array's source metadata ([§4.4](#44-tiles)) |
| `tiles/<n>/c/<coords>` | chunk | [`CziChunk`](#type-czichunk) | a tile, or a band of it ([§4.4](#44-tiles)); a plane without a tile has no chunk |
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node of an input read as a store ([§7.9](#79-several-files)), when it has source metadata: `{"empty": E}`, present when a file read is empty ([§13](#13-the-sources-bytes)); the convention writes no arrays of its own under `refkv_source` |
| `refkv_source/file` | object | [the reference `(0, 0, Z)`](#table-source) | a file input's bytes, whole, `Z` its size; present when `Z` is not 0 ([§13](#13-the-sources-bytes)) |
| `refkv_source/objects/<k>` | object | [the reference `(i, 0, s)`](#table-source) | of an input read as a store, each file read whose size is not 0 and that no other entry references whole, `k` its key escaped ([§13](#13-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<k>` | an image's index, in decimal, from 0 in series order ([§3.3](#33-series)) |
| `<d>` | a level's index in its image, in decimal, from 0 in the order of [§3.5](#35-regular-levels) |
| `<n>` | a tile array's index, in decimal, from 0 in increasing order of the index of its first tile ([§4.4](#44-tiles)) |
| `<coords>` | the chunk's coordinates along the array's axes, in decimal, one key segment each: `<t>/<c>/<z>/<y>/<x>`, each of `t`, `c` and `z` only for the axes present (so it stands for two to five segments) |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with the source
metadata of [§5.1](#51-the-root) as the member `"czi"`, and so does `refkv_source` when it has
source metadata, of an input read as a store ([§13](#13-the-sources-bytes)). Its CMO is:

```json
{
  "uuid": "7a0733c7-d4be-4482-a64f-6904d9354ea5",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/czi/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/czi/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a CZI source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO, with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"7a0733c7-d4be-4482-a64f-6904d9354ea5"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/czi/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-czi-v<N>/formats/czi/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/czi/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-czi-v<N>/formats/czi/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a CZI source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, and what the URLs of each name, are those of
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**.

These other nodes declare it, each with `{"czi": S}`:

| node | `S` |
|---|---|
| every image group whose series key has a dimension ([§4.2](#42-images)) | [`CziImage`](#type-cziimage) |
| every tile array ([§4.4](#44-tiles)) | [`CziTile`](#type-czitile) |

No other node declares it: not an image group whose series key has no dimension, an image's
arrays, `OME` or `tiles`.

## 2. The source

All integers are little-endian; `i32`, `i64` are signed, `u8` unsigned.
Offsets are from the start of the file.

### 2.1 Segments

A CZI file is a sequence of **segments**. A segment at offset `o` starts with
a 32-byte header: 16 bytes of **id** (ASCII, NUL-padded), `i64`
**AllocatedSize** `A`, `i64` **UsedSize** `U`; its data is the `A` bytes
from `o + 32`, of which the first `U` are used (`U = 0` means `U = A`, as
early writers left it). The next segment starts at `o + 32 + A`. The ids are:

| id | segment |
|---|---|
| `ZISRAWFILE` | the file header, at offset 0 |
| `ZISRAWDIRECTORY` | the subblock directory |
| `ZISRAWSUBBLOCK` | a subblock: one tile of one plane |
| `ZISRAWMETADATA` | the metadata XML |
| `ZISRAWATTDIR` | the attachment directory |
| `ZISRAWATTACH` | an attachment |
| `DELETED` | a segment a writer has given up; its data is what it held |

A segment is **referenced** when the file header, the directory or the
attachment directory gives its offset ([§2.2](#22-the-file-header)–[§2.6](#26-attachments)); the rest are found by the
**walk** ([the profile §7.2](#72-structures-and-the-walk)), which
visits the segments in file order from offset 0 and stops at the first offset
where no segment header can be read; the bytes from there to the end of the
file are the **tail**.

### 2.2 The file header

The `ZISRAWFILE` segment's data starts with these 80 bytes (the rest of the 512 is spare):

| bytes | field |
|---|---|
| 0–3 | `i32` Major |
| 4–7 | `i32` Minor |
| 8–15 | `i32` × 2 reserved |
| 16–31 | 16 bytes PrimaryFileGuid |
| 32–47 | 16 bytes FileGuid |
| 48–51 | `i32` FilePart |
| 52–59 | `i64` SubBlockDirectoryPosition |
| 60–67 | `i64` MetadataPosition |
| 68–71 | `i32` UpdatePending |
| 72–79 | `i64` AttachmentDirectoryPosition |

Major MUST be 1. FilePart is 0 but in a part of an image split over several files
(`name.czi`, `name(1).czi`, ...), which [§7.9](#79-several-files) reads, and which is not an input.

A **GUID** is written as text in the 36-character form whose first three
groups are the `u32`, `u16` and `u16` at its bytes 0–3, 4–5 and 6–7 read
little-endian, and whose last two groups are its bytes 8–9 and 10–15 in
order, in lowercase hexadecimal (as Windows and libCZI write a GUID).

### 2.3 The subblock directory

At SubBlockDirectoryPosition, which MUST be the offset of a
`ZISRAWDIRECTORY` segment, the data is `i32` EntryCount `N` (0 ≤ `N` ≤
2^21, a budget, [§7.3](#73-rejection)), 124 spare bytes, then `N` **entries** back to back, all within the
segment's used bytes. Each entry has schema `DV` (an entry of schema `DE`,
or of any other schema, rejects the input):

| bytes | field |
|---|---|
| 0–1 | `DV` |
| 2–5 | `i32` PixelType ([§3.1](#31-pixel-types-and-codecs)) |
| 6–13 | `i64` FilePosition, the subblock segment's offset |
| 14–17 | `i32` FilePart ([§7.9](#79-several-files)) |
| 18–21 | `i32` Compression ([§3.1](#31-pixel-types-and-codecs)) |
| 22–27 | 6 spare bytes; byte 22 is the **pyramid type** (0 none, 1 single subblock, 2 multi subblock) |
| 28–31 | `i32` DimensionCount `d` |
| 32 ... | `d` **dimension entries** of 20 bytes |

A dimension entry is 20 bytes:

| bytes | field |
|---|---|
| 0–3 | **dimension** id |
| 4–7 | `i32` Start |
| 8–11 | `i32` Size |
| 12–15 | `f32` StartCoordinate |
| 16–19 | `i32` StoredSize |

The id MUST be one of the letters
`X Y Z C T R S I H V B M` followed by three NUL bytes, no letter twice in
one entry, and `X` and `Y` MUST be present; `d` is therefore 2 to 12. The letters:

| letter | dimension | Size and StoredSize |
|---|---|---|
| `X`, `Y` | the subblock's **logical rectangle** (Start, Size: where it lies, in the pixels of the full-resolution image) and its **stored size** (StoredSize: the pixels it holds) | MUST be at least 1 |
| `Z` | depth | MUST be 1 |
| `C` | channel | MUST be 1 |
| `T` | time | MUST be 1 |
| `R` | rotation | MUST be 1 |
| `S` | scene | MUST be 1 |
| `I` | illumination | MUST be 1 |
| `H` | phase | MUST be 1 |
| `V` | view | MUST be 1 |
| `B` | block, deprecated | MUST be 1 |
| `M` | the mosaic tile index | any Size, which some writers set wrongly on pyramid tiles |

For every letter but `X`, `Y` and `M`, whose Size and StoredSize are 1, the subblock lies at
index Start of that dimension.

**Subblock `i`** is the subblock of the `i`-th entry (`0 ≤ i < N`), its
**index**.

### 2.4 Subblocks

At an entry's FilePosition, which MUST be the offset of a `ZISRAWSUBBLOCK`
segment, the data is, by bytes from its start (the parts from `L` on start at `o + 32 + L`):

| bytes | field |
|---|---|
| 0–3 | `i32` MetadataSize `m`, at least 0 |
| 4–7 | `i32` AttachmentSize `a`, at least 0 |
| 8–15 | `i64` DataSize `n`, at least 0 |
| 16 to `L − 1` | the subblock's own copy of its directory entry (schema `DV`, with its own DimensionCount `d'`, 0 ≤ `d'` ≤ 40), padded to the **header length** `L = max(256, 16 + 32 + 20 × d')` bytes from the start of the data |
| `m` bytes from `L` | the subblock's **metadata** (an XML fragment, `<METADATA>...`) |
| `n` bytes from `L + m` | its **data** (its pixels, coded as Compression says) |
| `a` bytes from `L + m + n` | its **attachment** (for example a valid-pixel mask, when the metadata says `CHUNKCONTAINER`) |

All of these MUST lie within the file.

The subblock's copy of its entry is the `32 + 20 × d'` bytes after its first
16; it **agrees** with the directory when it has the same bytes as the
directory entry. A subblock whose copy does not agree is **unplaced** ([§3.2](#32-conforming-and-unplaced-subblocks)).

### 2.5 The metadata segment

When MetadataPosition is not 0, it MUST be the offset of a `ZISRAWMETADATA`
segment, whose data is, within the file:

| bytes | field |
|---|---|
| 0–3 | `i32` XmlSize `x`, at least 0 |
| 4–7 | `i32` AttachmentSize `b`, at least 0 |
| 8–255 | 248 spare bytes |
| `x` bytes from 256 | the **metadata XML** |
| `b` bytes from `256 + x` | the **metadata attachment** (unused by current writers) |

### 2.6 Attachments

When AttachmentDirectoryPosition is not 0, it MUST be the offset of a
`ZISRAWATTDIR` segment, whose data is, within the file:

| bytes | field |
|---|---|
| 0–3 | `i32` EntryCount `K` (0 ≤ `K` ≤ 2^16, a budget, [§7.3](#73-rejection)) |
| 4–255 | 252 spare bytes |
| `128 × K` bytes from 256 | `K` **attachment entries** of 128 bytes |

An entry of schema `A1` (bytes 0–1) is:

| bytes | field |
|---|---|
| 0–1 | `A1` |
| 2–11 | 10 spare bytes |
| 12–19 | `i64` FilePosition |
| 20–23 | `i32` FilePart ([§7.9](#79-several-files)) |
| 24–39 | 16 bytes ContentGuid |
| 40–47 | 8 bytes ContentFileType |
| 48–127 | 80 bytes Name |

Its FilePosition MUST be the offset of a `ZISRAWATTACH` segment, whose data is, within the
file:

| bytes | field |
|---|---|
| 0–7 | `i64` DataSize `s`, at least 0 |
| 8–15 | 8 spare bytes |
| 16–143 | its own copy of the 128-byte entry |
| 144–255 | spare bytes to 256 |
| `s` bytes from 256 | the **attachment data** |

Attachment `k` is the `k`-th entry. An entry of another schema is left as it is
and not followed, as libCZI does.

Writers use these ContentFileTypes:

| ContentFileType | content |
|---|---|
| `CZTIMS` | TimeStamps |
| `CZEVL` | EventList |
| `CZFOC` | FocusPositions |
| `CZLUT` | LookupTables |
| `JPG` | Thumbnail |
| `CZI`, `ZISRAW` | an embedded CZI file: Label, SlidePreview, Prescan |
| `Zip-Comp`, `ZIP` | gzip: Profile |
| `CZEXP`, `CZHWS`, `CZMVM`, `CZFBMX` | XML |
| `PNG`, `CZPML`, `BINARY` | |

### 2.7 The metadata XML

The layout reads a few values of the metadata XML ([§4](#4-output)); all of it is in
the file's bytes ([§13](#13-the-sources-bytes)). The XML is read whole, within the budget
`czi.max_xml` ([§7.3](#73-rejection)). When its bytes (after a leading `EF BB BF`, which is
skipped) are valid UTF-8, its text `X` is read by the
tag scan of [the TIFF convention §3](../tiff/spec.md#3-ome-xml) (skipped
sections, tags, attribute values with references decoded). Otherwise no
value is read from it.

**Elements.** The scan's tags nest: a start tag that is not self-closing
opens an element; an end tag closes the innermost open element of the same
name and every element opened after it (an end tag that matches no open
element is ignored). An element's **children** are the elements opened while
it is the innermost open one. The **root** is the first element opened at
depth 0. A **path** `A/B/C` names, from the root named `ImageDocument`, the
first child named `A`, its first child named `B`, and so on; `A/B/C[k]`
names the `k`-th (from 0) child named `C`. An element's **text** is read as
the TIFF convention reads a `UUID` element's text (the characters up to the
next tag, skipped sections removed, references decoded, whitespace trimmed).
A **decimal** is a text matching
`[+-]?([0-9]+(\.[0-9]*)?|\.[0-9]+)([eE][+-]?[0-9]+)?` whose value is finite;
an **integer** is a text of one or more digits, at most 2^53 − 1.

The values read, each absent when its element or attribute is:

| value | unit | read from | as |
|---|---|---|---|
| `PX`, `PY`, `PZ` | meters | the text of `Value`, the first child of the first child `Distance` of `Metadata/Scaling/Items` whose attribute `Id` is `X`, `Y`, `Z` | a decimal that is positive, else absent |
| `INC` | seconds | the text of `Metadata/Information/Image/Dimensions/T/Positions/Interval/Increment` | a positive decimal |
| `BITS` | | the text of `Metadata/Information/Image/ComponentBitCount` | an integer |
| channel `k`'s info channel | | `Metadata/Information/Image/Dimensions/Channels/Channel[k]`: its attribute `Name`, the text of its child `Color`, and its child `ComponentBitCount` | `ComponentBitCount` an integer text |
| channel `k`'s display channel | | `Metadata/DisplaySetting/Channels/Channel[k]`: its `Name`, the text of its child `Color`, and its children `Low` and `High` | `Low` and `High` decimal texts: the display's black and white points as fractions of the pixel type's range, as libCZI reads them |
| scene `s`'s name | | the attribute `Name` of the first child `Scene` of `Metadata/Information/Image/Dimensions/S/Scenes` whose attribute `Index` is an integer equal to `s` | absent when that `Scene` has no `Name`, even if a later one has |

A **color** is a text `#AARRGGBB` or `#RRGGBB` of hexadecimal digits (either
case); its value is `RRGGBB` in uppercase.

## 3. Placement

### 3.1 Pixel types and codecs

| PixelType | name | data type | samples `p` | bytes per pixel `q` |
|---|---|---|---|---|
| 0 | Gray8 | `uint8` | 1 | 1 |
| 1 | Gray16 | `uint16` | 1 | 2 |
| 2 | Gray32Float | `float32` | 1 | 4 |
| 3 | Bgr24 | `uint8` | 3 | 3 |
| 4 | Bgr48 | `uint16` | 3 | 6 |
| 8 | Bgr96Float | `float32` | 3 | 12 |
| 9 | Bgra32 | `uint8` | 4 | 4 |
| 10 | Gray64ComplexFloat | `complex64` | 1 | 8 |
| 11 | Bgr192ComplexFloat | `complex64` | 3 | 24 |
| 12 | Gray32 | `int32` | 1 | 4 |
| 13 | Gray64Float | `float64` | 1 | 8 |

Any other PixelType rejects the input. A subblock's pixels are its stored
height rows of its stored width pixels, each `p` samples, interleaved, of
the data type, little-endian.

| Compression | name | pixel types | codecs after `transpose` ([§9](#9-arrays)) | sample order |
|---|---|---|---|---|
| 0 | uncompressed | all | `bytes` | B, G, R, A |
| 1 | JpgFile | Gray8, Gray16, Bgr24 | `imagecodecs_jpeg`; `imagecodecs_ljpeg` for a lossless stream | R, G, B |
| 2 | LZW | all | `bytes`, `imagecodecs_lzw` | B, G, R, A |
| 3 | lossless JPEG | Gray8, Gray16 | `imagecodecs_ljpeg` | |
| 4 | JpgXr | Gray8, Gray16, Gray32Float, Bgr24, Bgr48, Bgr96Float, Bgra32 | `imagecodecs_jpegxr` | R, G, B, A |
| 5 | Zstd0 | all | `bytes`, `zstd` | B, G, R, A |
| 6 | Zstd1 | all | `bytes`, `zstd`; with hi-lo packing `bytes`, `numcodecs.shuffle`, `zstd` | B, G, R, A |

Any other Compression (7 chunked-extensible, 100 to 999 camera raw, 1000 and up
system raw, and unknown values), and a listed Compression with a pixel type its
row does not list, rejects the input. Raw data is a camera's or a system's own
coding, which no codec of [§9](#9-arrays) decodes.

Compression 2 is LZW in Bio-Formats and czifile, and libCZI does not read it. Compression 3 is
named by czifile alone, as "JPEG lossless (undocumented)", without a decoder; Bio-Formats and libCZI
have no such value, so no reader checks what the profile does with it. So what these subblocks hold
is decided from their streams
([§3.2](#32-conforming-and-unplaced-subblocks)):

- **LZW** is TIFF's ([tiff §4.3](../tiff/spec.md#43-data-types-and-codecs)), as both readers decode it: codes
  packed most significant bit first, a property of the stream and not of any byte order. It decodes
  to the bytes an uncompressed subblock holds, little-endian and in stored sample order, as
  Bio-Formats' own decoder reads them. No CZI writer is known to run on past a subblock, so the stock
  codec fits, and not `refkv.tiff_lzw`.
- **Lossless JPEG** has no color transform, so its components are in the order its writer gave them,
  which nothing states. The profile would have to guess which channel is which, so Bgr24 and Bgr48
  are rejected.
- **JPEG with Gray16** can't hold 16-bit samples in its DCT process, which stops at 12 bits. No
  document or public file says what a writer puts there, so the frame header decides:

  | stream | what it reads as | layout |
  |---|---|---|
  | lossless (SOF3) | `uint16`, in Bio-Formats and czifile alike | `imagecodecs_ljpeg`, as under Compression 3; so too for Gray8 |
  | DCT, 12-bit samples | `uint16` with its values as coded, in czifile; Bio-Formats does not read it | `imagecodecs_jpeg` |
  | DCT, 8-bit samples | values from 0 to 255: `imagecodecs_jpeg` gives them, with no message, in an array that says it has 16 bits, and czifile gives `uint8`; Bio-Formats does not read it | none: it has no faithful `uint16` form, so it has no coded size |

  Bgr48 stays rejected, as no reader has been checked on 12-bit color.

Each codec's JSON form, exactly:

| codec | JSON form | what it is |
|---|---|---|
| `bytes` | `{"name": "bytes", "configuration": {"endian": "little"}}`, and `{"name": "bytes"}` (no configuration) for the 1-byte types `uint8` ([§9](#9-arrays)) | |
| `zstd` | `{"name": "zstd", "configuration": {"level": 0, "checksum": false}}` | the zarr-extensions `zstd` codec; level 0 is the encoder's default and does not affect decoding |
| `imagecodecs_jpeg` | that of [§9](#9-arrays) | one complete JPEG stream |
| `imagecodecs_ljpeg` | that of [§9](#9-arrays) | one complete lossless JPEG stream |
| `imagecodecs_lzw` | that of [§9](#9-arrays) | one complete LZW stream, decoding to the bytes `bytes` reads |
| `imagecodecs_jpegxr` | `{"name": "imagecodecs_jpegxr"}`, with no configuration | an array-to-bytes codec, each chunk one JPEG XR file (ITU-T T.832 with its TIFF-like container, as the subblock holds it), decoding as `imagecodecs.jpegxr_decode` (jxrlib) does to `[y, x]`, or to `[y, x, c]` with the samples in the order jxrlib gives them (R, G, B, and A for `Bgra32`), after which `transpose` applies. Its encoded form is jxrlib's, so it needs nothing beyond the chunk's shape and data type. It is not in the zarr-extensions registry; imagecodecs-zarr provides it to zarr-python (refkv's `images` extra installs it), and its registration and a Neuroglancer decoder are a follow-up ([formats/czi/plan.md §7](plan.md#7-decisions-on-the-open-questions)) |
| `numcodecs.shuffle` | `{"name": "numcodecs.shuffle", "configuration": {"elementsize": 2}}` | a bytes-to-bytes codec: numcodecs' `Shuffle` with element size 2, as zarr-python 3 names it (`zarr.codecs.numcodecs.Shuffle`). Its encoded bytes are byte 0 of every 2-byte element, then byte 1 of every element |

A Zstd1 subblock with hi-lo packing holds exactly what `numcodecs.shuffle` encodes: its
decompressed bytes are the low bytes of all its 16-bit values, then their high bytes
(libCZI's `LoHiBytePackStrided`), over the whole subblock, color samples included. So the
chain of such a subblock is `bytes`, `numcodecs.shuffle`, `zstd`: the zstd frame decompresses
to shuffled bytes, which unshuffle to the little-endian pixels. (A registry `shuffle` codec
would replace the `numcodecs.` name; that is a follow-up,
[formats/czi/plan.md §7](plan.md#7-decisions-on-the-open-questions).)

**Sample order.** The `c` samples of a pixel are in the order the codec gives them: as
stored (B, G, R, A) for uncompressed, LZW and Zstd data, and R, G, B (A) for JPEG and JPEG XR,
which decode to RGB. Transpose reorders axes, not indices, so the order is kept, and named in
`omero` ([§4.3](#43-image-arrays)).

A Zstd1 subblock's data starts with a **Zstd1 header**: the byte 1 (header
length 1, no packing), or the bytes 3, 1, `f` (header length 3, hi-lo
packing when bit 0 of `f` is set); the zstd frame follows it. A Zstd0
subblock's data is the zstd frame.

### 3.2 Conforming and unplaced subblocks

A subblock's **coded size** is the width and height its data holds, and its
**codec form** is its PixelType, Compression, for Zstd1 its hi-lo flag, and for JpgFile whether its
stream is lossless. Its coded size, by its Compression (`W`, `H` its stored width and height):

| Compression | coded size | when |
|---|---|---|
| uncompressed | its stored size | `n ≥ W × H × q`; the first `W × H × q` bytes are its pixels and the rest, if any, its **trailing bytes** |
| Zstd0, Zstd1 | its stored size | its Zstd1 header (for Zstd1) is one of those of [§3.1](#31-pixel-types-and-codecs), hi-lo packing is only on Gray16 and Bgr48, and its zstd frame header declares a content size of `W × H × q` bytes and no dictionary ([the profile §7.4](#74-codec-headers)) |
| JpgFile | the width and height of its JPEG frame header | SOF0, SOF1 or SOF2, `p` components, samples of 12 bits for Gray16 and of 8 bits otherwise; or, for Gray8 and Gray16, what lossless JPEG's row says |
| LZW | its stored size | its stream starts with the Clear code ([the profile §7.4](#74-codec-headers)) |
| lossless JPEG | the width and height of its JPEG frame header | SOF3, `p` components, samples of 2 to 8 bits for Gray8 and of 9 to 16 bits for Gray16 |
| JpgXr | the `ImageWidth` and `ImageHeight` of its JPEG XR container | its `PixelFormat` is one this subblock's pixel type admits (the profile [§7.4](#74-codec-headers)) |

A subblock is **unplaced** when its copy of its entry does not agree ([§2.4](#24-subblocks)),
or when it has no coded size by these rules (its data is too short, or its
codec header cannot be read or does not match). An unplaced subblock is in
no image and is no tile: its data is in the file's bytes only ([§13](#13-the-sources-bytes)). Every other
subblock is **placed**, and **conforming** when its coded size is its stored
size. (Some writers store a pyramid edge tile of `ceil(N/2)` pixels in the
directory but encode `floor(N/2)`; such a JPEG, lossless JPEG or JPEG XR subblock is placed
but not conforming, and becomes a tile of its coded size, [§4.4](#44-tiles).)

### 3.3 Series

A placed subblock's **series key** is, for each of `S`, `B`, `H`, `I`, `R`,
`V` in this order, `(0)` when its entry lacks the dimension and `(1, Start)`
when it has it. Subblocks with equal keys form a **series**; series are
ordered by their keys (lexicographically, numbers by value). A series is one
image at most, because OME-NGFF 0.5 has room for one channel axis, one time
axis and space only: the other dimensions select the image.

Within a series, a subblock's **plane** is `(t, c, z)`, its `T`, `C` and `Z`
Start (0 for a dimension its entry lacks).

### 3.4 Layers

A placed subblock's **layer** says how far its stored pixels are minified
from the logical ones, by libCZI's rule
(`CSbBlkStatisticsUpdater::TryToDeterminePyramidLayerInfo`): with logical
size `(Wl, Hl)` and stored size `(W, H)`,

- if `Wl = W` and `Hl = H`, layer `(1, 0)`;
- otherwise let `f = Wl / W` if `W > H`, else `f = Hl / H` (binary64). The
  layer is `(2, n)` for the first row of this table with
  `v − δ ≤ f ≤ v + δ`, searched in order:

  | v | 2 | 4 | 8 | 16 | 32 | 64 | 128 | 256 | 512 | 1024 |
  |---|---|---|---|---|---|---|---|---|---|---|
  | δ | 0.1 | 0.2 | 0.4 | 0.8 | 1 | 1 | 1 | 2 | 4 | 10 |
  | n | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |

  and failing that `(3, n)` by this one:

  | v | 3 | 9 | 27 | 81 | 243 | 729 | 2187 |
  |---|---|---|---|---|---|---|---|
  | δ | 0.1 | 0.2 | 0.8 | 1.5 | 2 | 5 | 15 |
  | n | 1 | 2 | 3 | 4 | 5 | 6 | 7 |

  and failing both, the subblock has no layer.

The pyramid type byte is not used (libCZI calls it legacy). A layer-0 image
stored subsampled (as Airyscan "fast" modes do) has a layer above 0 and no
layer `(1, 0)`; one stored supersampled (PALM) has none.

### 3.5 Regular levels

Let `B` be the conforming subblocks of a series that have one layer `λ`.
`B` is **regular** when all of these hold:

1. All of `B` have the same codec form ([§3.2](#32-conforming-and-unplaced-subblocks)).
2. Let `Wl`, `Hl` be the largest logical width and height, `W`, `H` the
   largest stored width and height, in `B`. Then `Wl = F × W` and
   `Hl = F × H` for one integer `F ≥ 1`, the level's **factor**.
3. Let `x0`, `y0` be the least X and Y Start in `B`. Every subblock's X
   Start is `x0 + i × Wl` and Y Start is `y0 + j × Hl` for integers `i`,
   `j ≥ 0`, its **column** and **row**. Let `m` and `r` be one more than the
   largest column and row.
4. No two subblocks of `B` have the same plane, column and row.
5. Every subblock of a column `i < m − 1` has logical width `Wl` and stored
   width `W`; the subblocks of column `m − 1` all have the same logical width
   and the same stored width `W'` (`1 ≤ W' ≤ W`). Likewise every subblock of
   a row `j < r − 1` has logical height `Hl` and stored height `H`, and those
   of row `r − 1` all the same logical height and stored height `H'`.

That is: equal tiles on a lattice, without overlap, of which only the last
column may be narrower and the last row shorter, as the edge of the scanned
region clips them. Missing cells are allowed (they read as the fill value).
A regular `B` is a **level** of the series' image, with tile size `(W, H)`,
edge sizes `(W', H')`, origin `(x0, y0)` and factor `F`; its stored extent is
`(m − 1) × W + W'` by `(r − 1) × H + H'` pixels. A level is **clipped** when
`W' < W` or `H' < H`.

The levels of a series are ordered by factor, and levels of equal factor
by layer (`(kind, n)`, lexicographically). The first level's pixel type is
the **image's pixel type**; a level of another pixel type is not a level
of the image (its subblocks are tiles), so that every dataset of an image
has the same data type and the same samples.

When `B` is not regular, every subblock of `B` is a tile ([§4.4](#44-tiles)); so is every
placed subblock without a layer, and every placed subblock that is not
conforming. A series has an image when it has at least one level.

(Typical results: a confocal stack, a line scan or a non-overlapping tile
scan is one level; a widefield or slide-scanner tile scan, whose tiles
overlap at stage positions, gives tiles at layer 0, and its pyramid layers,
which ZEN computes on a lattice, give levels, clipped at the region's far
edges. A pyramid of "minimal coverage", whose tiles are clipped on any side
around an irregular scan region, gives tiles.)

## 4. Output

### 4.1 The hierarchy

The nodes, whose entries are listed in [Layout](#layout):

| node | when | what |
|---|---|---|
| `zarr.json` | always | the root group, declaring the convention ([§1](#1-declaration)). When some series has an image, its attributes have `"ome": {"version": "0.5", "bioformats2raw.layout": 3}` |
| `OME/zarr.json` | some series has an image | a group with `{"ome": {"version": "0.5", "series": ["0", "1", ...]}}`, one per image |
| `<k>/zarr.json` and its arrays `<k>/<d>` | for each image | image `k` ([§4.2](#42-images), [§4.3](#43-image-arrays)), the images numbered from 0 in series order |
| `tiles/zarr.json` | there is a tile | a group with empty attributes, holding the tile arrays `tiles/<n>`, numbered from 0 ([§4.4](#44-tiles)) |
| `refkv_source/zarr.json` | an input read as a store, whose source metadata node has a member | `{"empty": E}`, present when a file read is empty ([§13](#13-the-sources-bytes)) |

A file in which no series has an image (no subblock is placed, or every placed subblock is a
tile) is accepted: its output is the root, without `ome`, the tiles if any, and
the references to the source's bytes ([§13](#13-the-sources-bytes)).

### 4.2 Images

Image `k` is an image ([§10](#10-images)) whose
datasets are its series' levels in the order of [§3.5](#35-regular-levels), at paths
`"0"`, `"1"`, .... Its `name` is the scene name of its `S` Start
([§2.7](#27-the-metadata-xml)) when the series has `S` and the name is present, not empty and
at most 256 bytes in UTF-8; otherwise its multiscale has no `name`.

Its source metadata is a `CziImage` when its series key has a dimension; when the key has
none, it has no source metadata (and does not declare the convention, [§1](#1-declaration)):

<a id="type-cziimage"></a>**`CziImage`**, an image group's `S`:

| member | type | presence | value |
|---|---|---|---|
| `dimensions` | [`CziDimensions`](#type-czidimensions) | required | the dimensions of the series key |

<a id="type-czidimensions"></a>**`CziDimensions`**: the Start of each of `S`, `B`, `H`, `I`,
`R`, `V` the series key has, in that order (at least one):

| member | type | presence | value |
|---|---|---|---|
| `S` | integer | optional | the scene's Start, when the key has `S` |
| `B` | integer | optional | the block's Start, when the key has `B` |
| `H` | integer | optional | the phase's Start, when the key has `H` |
| `I` | integer | optional | the illumination's Start, when the key has `I` |
| `R` | integer | optional | the rotation's Start, when the key has `R` |
| `V` | integer | optional | the view's Start, when the key has `V` |

**Axes.** Over the subblocks of all the image's levels, let `lo_t`, `hi_t`
be the least and largest `t` of their planes, and likewise for `c` and `z`.
The axes are `t` if `hi_t > lo_t`; `c` if `hi_c > lo_c` or `p > 1`; `z` if
`hi_z > lo_z`; then `y`, `x`. A plane's index along `t` is `t − lo_t`, along
`z` is `z − lo_z`; channel `c` occupies the indexes
`(c − lo_c) × p` to `(c − lo_c) × p + p − 1`, one per sample. (A level that
lacks some planes has those chunks absent.)

### 4.3 Image arrays

The array of a level, at `<k>/<d>` ([§9](#9-arrays)):

<a id="type-czilevelarray"></a>**`CziLevelArray`**, a level's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `hi_t − lo_t + 1`, `(hi_c − lo_c + 1) × p`, `hi_z − lo_z + 1` (each for its axis), then the stored extent `(r − 1) × H + H'` and `(m − 1) × W + W'` |
| `data_type` | string | required | the image's pixel type's ([§3.1](#31-pixel-types-and-codecs)) |
| `chunk_grid` | object or [`CziRectilinearGrid`](#type-czirectilineargrid) | required | from the chunk lengths (**Chunk grid**, below): when every length is an integer, the regular grid of those lengths, `{"name": "regular", "configuration": {"chunk_shape": [...]}}`; otherwise (the level is **clipped**, or has short row bands) its chunk grid is a `CziRectilinearGrid` |
| `fill_value` | number or array of number | required | 0 (`[0.0, 0.0]` for `complex64`) |
| `codecs` | array of object | required | [§3.1](#31-pixel-types-and-codecs)'s, of the level's codec form, with `transpose` ([§9](#9-arrays)) first when `p > 1` |
| `dimension_names` | array of string | required | the image's axes ([§4.2](#42-images)) |
| `attributes` | object | required | `{}` |

**Chunk grid.** The chunk lengths are 1 for `t` and `z`, `p` for `c`;
for `y` the integer `H` when `H' = H`, else the list `[[H, r − 1], H']`
(`r − 1` chunks of `H` rows, then one of `H'`), or with row bands (below)
the integer `b` of divisor bands or the list of short bands; for `x` the
integer `W` when `W' = W`, else `[[W, m − 1], W']`. (`r = 1` gives
`H' = H`, and `m = 1` gives `W' = W`, since `H` and `W` are the largest
stored sizes, so the lists of a clipped axis always have their run.) The
chunk grid of a level with a list among its lengths, clipped or of short
bands, is the zarr-extensions `rectilinear` grid
([chunk-grids/rectilinear](https://github.com/zarr-developers/zarr-extensions/tree/main/chunk-grids/rectilinear)),
exactly
`{"name": "rectilinear", "configuration": {"kind": "inline", "chunk_shapes": [L_0, ..., L_{d−1}]}}`:

<a id="type-czirectilineargrid"></a>**`CziRectilinearGrid`**, the chunk grid of a clipped level, or of a level or
tile array ([§4.4](#44-tiles)) of short row bands:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"rectilinear"` |
| `configuration` | [`CziRectilinearConfiguration`](#type-czirectilinearconfiguration) | required | the chunk lengths |

<a id="type-czirectilinearconfiguration"></a>**`CziRectilinearConfiguration`**:

| member | type | presence | value |
|---|---|---|---|
| `kind` | string | required | `"inline"` |
| `chunk_shapes` | array of (integer or array of (integer or array of integer)) | required | `[L_0, ..., L_{d−1}]`, `L_j` the length of axis `j`, in array order: an integer for a regular axis, and otherwise the list of its chunk lengths, in which an element `[v, n]` stands for `n` chunks of `v` and an integer for one chunk: for a clipped axis `[[H, r − 1], H']` (or `[[W, m − 1], W']`), and for `y` with short row bands the list of **Row bands** (below). The chunk lengths of a listed axis sum to its shape exactly |

For example, 16 columns of 1024 pixels whose last
is 959 wide, and 10 full rows, give `"chunk_shapes": [1024, [[1024, 15], 959]]`
for `[y, x]`. zarr-python 3.4 reads such an array (as `read_chunk_sizes`
shows) once `zarr.config.set({"array.rectilinear_chunks": True})` is set;
without it, it refuses the array's metadata.

**Row bands.** When the codec form is uncompressed and `W × H × q`
exceeds 2^24 bytes, chunks are bands of `b` rows. Let `b'` be the largest
divisor of `gcd(H, H')` with `b' × W × q ≤ 2^24` (at least 1):

- When `b' × W × q` is at least 2^20 bytes, the bands are **divisor
  bands** of `b = b'` rows. The `y` chunk length is then `b` (a regular
  grid of `b`, or in a rectilinear grid the integer `b`), and a tile of row
  `j` is the chunks `j × H / b` to `j × H / b + h / b − 1`, `h` being its
  stored height.
- Otherwise (as when `H` is prime, whose divisor bands would be one row
  each) the bands are **short bands** of `b = max(1, ⌊2^24 / (W × q)⌋)`
  rows, the most within 2^24 bytes, and the last band of each tile row is
  shorter: a tile row of height `h` (`H`, or `H'` for row `r − 1`) is
  `⌊h / b⌋` bands of `b` rows, then one of `h mod b` rows when `b` does
  not divide `h`. The `y` chunk length is the list of these bands'
  heights, tile row by tile row, in which consecutive equal heights are one
  element `[v, n]` (`n ≥ 2`) and a height alone is its integer, so the
  level's chunk grid is a [`CziRectilinearGrid`](#type-czirectilineargrid),
  whether or not it is clipped. A tile of row `j` is the chunks
  `j × ⌈H / b⌉` to `j × ⌈H / b⌉ + ⌈h / b⌉ − 1`, its band `k` rows `k × b`
  to `min(k × b + b, h) − 1`. For example, uncompressed tiles 4096 pixels
  wide and 4099 high of `q = 4`, in 3 full rows, have `b' = 1` (4099 is
  prime) and `b = 1024`, and the `y` length
  `[[1024, 4], 3, [1024, 4], 3, [1024, 4], 3]`.

**Scale and translation.** Every level has both; those of a level of factor `F` and origin
`(x0, y0)` ([§3.5](#35-regular-levels)) are:

| axis | scale | unit | translation |
|---|---|---|---|
| `x` | `PX × F`, the meters converted by [§11](#11-units) (`v × (1 / 1e-6)`); or `F` when `PX` is absent | `micrometer`; none when `PX` is absent | `(x0 + (F − 1) / 2) × PX'` |
| `y` | `PY × F`, converted likewise; or `F` when `PY` is absent | `micrometer`; none when `PY` is absent | `(y0 + (F − 1) / 2) × PY'` |
| `z` | `PZ`, converted likewise; or 1 | `micrometer`; none without `PZ` | 0 |
| `t` | `INC`; or 1 | `second`; none without `INC` | 0 |
| `c` | 1 | none | 0 |

`PX'` is `PX` in micrometers or 1 without it, and `PY'` likewise (computed in that order:
`F − 1`, the division, the sum, the product). No time step is derived from a TimeStamps
attachment when `INC` is absent: its times are in the file's bytes ([§13](#13-the-sources-bytes)), and need not
be evenly spaced. Translations are in CZI's **global pixel
frame**, scaled by the pixel size: subblock positions are pixels of one
frame for the whole file (X Start may be negative), so images of
different scenes, levels and tiles keep their places relative to each
other. The stage frame (a scene's `CenterPosition`, a subblock's
`StageXPosition`) is not used. The `(F − 1) / 2` puts a minified pixel's
center at the center of the full-resolution pixels it covers.

**omero.** When the image has at most 64 channel indexes, its `M` has
`"omero": {"channels": [...]}`, one [`OmeroChannel`](#type-omerochannel) per
index: for channel `c` (its absolute Start, not `c − lo_c`) and sample `s`:

| member | with `p = 1` | with `p > 1` |
|---|---|---|
| `label` | the info channel `c`'s `Name` if present, not empty and at most 256 bytes, else the display channel's, else `C<c>` | that label followed by a space and the sample's letter in the sample order of [§3.1](#31-pixel-types-and-codecs) (`B`, `G`, `R`, `A` or `R`, `G`, `B`, `A`) |
| `color` | the display channel's `Color`, else the info channel's, else `FFFFFF` | `0000FF` for B, `00FF00` for G, `FF0000` for R and `FFFFFF` for A |
| `active` | `true` | `true` |
| `window` | for `uint8` and `uint16`, `{"min": 0, "max": V, "start": S, "end": E}` (below); no window for other types | every sample of channel `c` has channel `c`'s window |

In the window, `V = 2^b − 1`, `b` the info
channel's `ComponentBitCount` when it is from 1 to the type's bits, else
`BITS` when it is, else the type's bits. `S` is the display channel's
`Low` times `T`, and `E` its `High` times `T` (each a product in
binary64), `T = 2^bits − 1` with the type's bits (255 or 65535: libCZI
scales the black and white points by the type's range, not by `b`);
without `Low`, `S` is 0, and without `High`, `E` is `V`.

**Chunks:** subblock `i` of the level, of plane `(t, c, z)`, column `i'`
and row `j`, is the chunk at `t − lo_t`, `c − lo_c`, `z − lo_z` (each for
its axis), `j`, `i'` (or its bands), a [`CziChunk`](#type-czichunk). The chunk holds the subblock's pixels
as its codec form codes them: the first `W × H × q` bytes of its data for
uncompressed (or a band's rows of them), the zstd frame after its Zstd1
header, the LZW or JPEG stream, or the JPEG XR file, each being its whole data
otherwise. Cells without a subblock have no chunk.

### 4.4 Tiles

The placed subblocks that are in no level of an image ([§3.5](#35-regular-levels)) are **tiles**.
One Zarr array holds all the planes of one **tile position**, not one
subblock:

- Two tiles have the same **position** when they are in the same series and
  have the same X and Y Start, logical width and height, stored width and
  height, coded width and height, and codec form. Tiles at the same X and Y
  Start whose sizes or codec forms differ (as a JPEG pyramid tile coded one
  row short, beside a full one) are different positions, and so different
  arrays.
- Taking the tiles in index order, a tile is in **copy** `k` of its position,
  `k` being the number of tiles before it with the same position and the
  same plane. So all the planes (`T`, `C`, `Z`) of a position share copy 0,
  and a tile whose position and plane repeat an earlier tile's (the same
  field acquired twice, at another `M`) is in copy 1, and so on: no two
  tiles of one copy have the same plane.

Each copy of each position is a **tile array** `tiles/<n>`
([§9](#9-arrays)), numbered from 0 in increasing
order of the index of its first tile:

<a id="type-czitilearray"></a>**`CziTileArray`**, a tile array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members, its axes, shape and
chunks as an image's level's ([§4.2](#42-images), [§4.3](#43-image-arrays)) over the array's
own tiles:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `lo` and `hi` of `t`, `c` and `z` over its tiles' planes give the extents of `t`, `c` (times `p`) and `z`, each for its axis; then its coded height and width |
| `data_type` | string | required | that of an image of its pixel type ([§4.3](#43-image-arrays)) |
| `chunk_grid` | object or [`CziRectilinearGrid`](#type-czirectilineargrid) | required | 1 for `t` and `z`, `p` for `c`, the coded height and the coded width, a regular grid; or, for a large uncompressed tile, the row bands of [§4.3](#43-image-arrays) in place of the coded height, with `W` the coded width, `H = H'` the coded height and `r = 1`: divisor bands give the regular grid of `b`, and short bands a `CziRectilinearGrid` whose `y` length is the list of the tile's bands (`[[b, n], H mod b]`, `n = ⌊H / b⌋`, or `[b, H mod b]` when `n` is 1) |
| `fill_value` | number or array of number | required | that of an image of its pixel type ([§4.3](#43-image-arrays)) |
| `codecs` | array of object | required | those of an image of its pixel type and codec form ([§4.3](#43-image-arrays)), `transpose` first when `p > 1` |
| `dimension_names` | array of string | required | its axes: `lo` and `hi` of `t`, `c` and `z` over its tiles' planes give them, as an image's ([§4.2](#42-images)) |
| `attributes` | object | required | a [`Declaration`](#type-declaration) whose source metadata is a [`CziTile`](#type-czitile) |

**Chunks:** the tile of plane `(t, c, z)` is the chunk at `t − lo_t`,
`c − lo_c`, `z − lo_z` (each for its axis), `0`, `0` (or its bands), a
[`CziChunk`](#type-czichunk), holding its pixels as [§4.3](#43-image-arrays) says. Planes
without a tile have no chunk.

**Source metadata:** where the array lies, and which planes it starts at; for example

```json
{"dimensions": {"S": 0}, "x": -104227, "y": 20275, "size": [1504, 2048],
 "stored_size": [1504, 2048], "planes": {"t": 0, "c": 0, "z": 0}, "copy": 0}
```

<a id="type-czitile"></a>**`CziTile`**, a tile array's `S`:

| member | type | presence | value |
|---|---|---|---|
| `dimensions` | [`CziDimensions`](#type-czidimensions) | optional | as an image's ([§4.2](#42-images)), absent when the series key has none |
| `x` | integer | required | the X Start |
| `y` | integer | required | the Y Start |
| `size` | array of integer | required | the logical width and height (the region of the full-resolution frame it covers), each at least 1 |
| `stored_size` | array of integer | required | the stored width and height, each at least 1 |
| `planes` | [`CziPlanes`](#type-cziplanes) | required | the planes at its index 0 |
| `copy` | integer | required | its copy `k`, at least 0 |

<a id="type-cziplanes"></a>**`CziPlanes`**: the `T`, `C` and `Z` Start of index 0 along each
of `t`, `c` and `z` (for an axis the array lacks, the one plane all its tiles have):

| member | type | presence | value |
|---|---|---|---|
| `t` | integer | required | the `T` Start of index 0 along `t` |
| `c` | integer | required | the `C` Start of index 0 along `c` |
| `z` | integer | required | the `Z` Start of index 0 along `z` |

A tile array's document has these members only ([`CziTileArray`](#type-czitilearray),
[`CziTile`](#type-czitile)), so its size is bounded
whatever the number of planes; the number of tile arrays is at most the
number of subblocks. Which subblock each chunk holds follows from the
directory entries ([§2.3](#23-the-subblock-directory)): subblock `i`, of series key, position and plane
as its entry's dimension entries give, is the chunk of its plane in the array of its position
and copy. Tiles carry no OME-NGFF metadata: their place in an image's frame
is `x`, `y`, `size`, and their pixel size the image's scaled by `size` over
the coded size. (With 1000 positions of 4 channels and 50 planes, a tile
scan has 1000 tile arrays, not 200000.)

## 5. Source metadata

### 5.1 The root

<a id="type-cziroot"></a>**`CziRoot`**, the root's `S`: the file header
([§2.2](#22-the-file-header)):

| member | type | presence | value |
|---|---|---|---|
| `version` | array of integer | required | `[Major, Minor]` |
| `primary_file_guid` | string | required | PrimaryFileGuid, as [§2.2](#22-the-file-header) writes a GUID |
| `file_guid` | string | required | FileGuid, likewise |
| `file_part` | integer | required | `0` |
| `update_pending` | integer | required | UpdatePending |
| `parts` | array of string | when the input is read as a store ([§7.9](#79-several-files)) | the key of each part, in order |

Everything else the file holds is in its bytes, which the hierarchy references at
`refkv_source/file`, or, for an input read as a store, its files' at `refkv_source/objects/`
([§13](#13-the-sources-bytes)).

## 6. Example

The root of a slide scan at `https://example.org/a.czi` (one scene, Gray16
JPEG XR, overlapping layer-0 tiles and five pyramid levels; this is
`2023_11_30__RecognizedCode-27.czi` of the corpus):

```json
{
  "zarr_format": 3,
  "node_type": "group",
  "attributes": {
    "ome": {"version": "0.5", "bioformats2raw.layout": 3},
    "zarr_conventions": ["(the CMO of §1)"],
    "refkv_zarrified": {
      "profile": "czi",
      "version": 0,
      "source": {"url": "https://example.org/a.czi"},
      "czi": {
        "version": [1, 0],
        "primary_file_guid": "7d8bda89-6a0c-45d1-99a2-5ed155788eba",
        "file_guid": "7d8bda89-6a0c-45d1-99a2-5ed155788eba",
        "file_part": 0,
        "update_pending": 0
      }
    }
  }
}
```

Image `0`'s `ome` (levels of factor 2, 4, 8, 16 and 32; level 0 has
`x0 = -104227`, `y0 = 20275`; `PX = PY = 3.444225755520869E-07` m):

```json
{
  "version": "0.5",
  "multiscales": [{
    "name": "ScanRegion0",
    "axes": [
      {"name": "y", "type": "space", "unit": "micrometer"},
      {"name": "x", "type": "space", "unit": "micrometer"}
    ],
    "datasets": [
      {"path": "0", "coordinateTransformations": [
        {"type": "scale", "scale": [0.6888451511041738, 0.6888451511041738]},
        {"type": "translation", "translation": [6983.3399306063375, -35897.95957077958]}]},
      "..."
    ]
  }],
  "omero": {"channels": [{"label": "EGFP", "color": "00FF5B", "active": true,
    "window": {"min": 0, "max": 16383, "start": 0, "end": 16383.75}}]}
}
```

Its level `0` (16 columns, 10 rows of 1024 × 1024 tiles, the last column
959 wide) is `uint16` of shape `[10240, 16319]` with the chunk grid
`{"name": "rectilinear", "configuration": {"kind": "inline", "chunk_shapes":
[1024, [[1024, 15], 959]]}}` and codecs
`[{"name": "imagecodecs_jpegxr"}]`. Each of the 264 overlapping layer-0 tiles
is a position of its own, the array `tiles/<n>` of shape `[2048, 1504]`. (The display channel's `High` is 0.25: the window ends at
0.25 × 65535.)

# Part 2. The profile

The CZI profile of [spec/zarrify.md](../../spec/zarrify.md) is [§7](#7-czi-profile) of this document. (Conformance is spec/zarrify.md's [Appendix A](../../spec/zarrify.md#appendix-a-conformance).) What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 7. CZI profile

### 7.1 Detection

**Signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/czi/profile.json](../../formats/czi/profile.json)): bytes 0–15 of `H` are
`5A 49 53 52 41 57 46 49 4C 45` (`ZISRAWFILE`) followed by six `00` bytes. No other profile's
signature matches these bytes.

### 7.2 Structures and the walk

Reading a segment header at `o` means reading its 32 bytes, which MUST lie
within the file; when the segment is referenced (steps 1–5), its id MUST
be the one expected, and its AllocatedSize and UsedSize MUST be from 0 to
2^53 − 1. Reading a structure means reading its bytes, which MUST lie
within the file; every offset and length read MUST be from 0 to
2^53 − 1 and every size field the convention says is at least 0 MUST be.
The zarrifier reads, in any order ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), evaluation order):

1. the file header: the segment header at 0 and its 80 bytes of data (the
   convention [§2.2](#22-the-file-header));
2. the directory: the segment header at SubBlockDirectoryPosition, then the
   4-byte EntryCount and the entries, from `o + 160` to at most
   `o + 32 + U` (`U` its UsedSize, or AllocatedSize when `U` is 0). An entry
   that does not end within these bytes rejects the input. EntryCount is
   checked (0 to 2^21) before any entry is read;
3. for each entry `i`: the segment header at its FilePosition and the
   subblock's first `L` bytes (`L` from its `d'`, [the convention §2.4](#24-subblocks); the
   first 256 bytes MUST lie within the file before `d'` is read), and,
   when its copy of its entry agrees with the directory, the codec header of
   its data ([§7.4](#74-codec-headers));
4. when MetadataPosition is not 0, the metadata segment's header and first
   8 bytes of data, and the XML, whose XmlSize past the budget `czi.max_xml` refuses the input
   before it is read;
5. when AttachmentDirectoryPosition is not 0, the attachment directory's
   header, EntryCount (0 to 2^16, checked first) and entries; for each `A1`
   entry, the attachment segment's header and first 256 bytes of data; and
   all the data of attachments whose form the convention decodes (`CZTIMS`, `CZFOC`, `CZEVL`);
6. **the walk.** From `o = 0`: if `o` is the file's size, the walk ends with
   an empty tail. Otherwise the segment header at `o` is a **segment** when
   it lies within the file, its id is 1 to 16 bytes of `A`–`Z`, `0`–`9` and
   `_` followed by NUL bytes to 16, its AllocatedSize `A` and UsedSize `U`
   are at least 0, and `o + 32 + A` is at most the file's size; the walk
   then continues at `o + 32 + A`. When it is not a segment, the walk ends and the tail is the
   bytes from `o` to the end of the file. A segment past the budget `czi.max_walk` of segments
   walked refuses the input ([§7.3](#73-rejection)). Only segment headers are read; a zarrifier MAY take
   those of referenced segments from step 1–5's reads, and read only the
   others, in order.

### 7.3 Rejection

The input is rejected when a read of [§7.2](#72-structures-and-the-walk) steps 1–5 lies outside the file,
when a rule of this profile fails, and wherever the convention says the
input is rejected or that something MUST hold: Major and FilePart ([§2.2](#22-the-file-header)),
the directory and its entries ([§2.3](#23-the-subblock-directory): segment id, EntryCount, schema `DV`,
dimension ids, counts and sizes), the subblock segments ([§2.4](#24-subblocks): id, sizes,
schema `DV` and `d'` of the subblock's copy, parts within the file), the
metadata segment and attachment directory when present ([§2.5](#25-the-metadata-segment), [§2.6](#26-attachments): ids,
counts, parts within the file, FilePart), pixel types and compressions
([§3.1](#31-pixel-types-and-codecs)), and the limits below. What only [§3.2](#32-conforming-and-unplaced-subblocks) decides (a subblock's coded
size) never rejects but past the budget `czi.max_header`: such a subblock is unplaced. The walk
([§7.2](#72-structures-and-the-walk) step 6) rejects only past the budget `czi.max_walk`. What only
the source metadata reads (the attachment forms) never rejects, nor does the metadata XML's
content.

**Limits.** These bound memory, time and the documents; exceeding one
rejects the input. Each but the array extent is a budget, by the name below, which a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): an input past one is a budget error
naming it, its message the check's with the prefix `budget: ` and the suffix ` (limit "<name>")`
(`budget: the directory's EntryCount <N> is not from 0 to 2097152 (limit "czi.max_entries")`). A
negative EntryCount is a plain rejection, with the same message, and so is the array extent, the
32-bit range of the file's sizes:

| limit | value | bounds | budget |
|---|---|---|---|
| directory entries `N` | 2^21 | requests (one subblock header each), the parse | `czi.max_entries` |
| attachment entries `K` | 2^16 | the parse | `czi.max_attachments` |
| series with an image | 2^16 | the `OME` series list (about 7 bytes per series), as for ND2 positions | `czi.max_images` |
| levels per image | 64 | the image's `multiscales` (the layer tables give at most 18) | `czi.max_levels` |
| segments walked | 2^23 | the walk, and a part's with no directory ([§7.9](#79-several-files)), which hold each segment: the segment after them refuses the input (`budget: more than 8388608 segments walked, the segment at <offset> past them (limit "czi.max_walk")`) | `czi.max_walk` |
| the metadata XML | 2^26 bytes | the parse, which reads it whole (`budget: the metadata XML of <x> bytes is longer than 67108864 bytes (limit "czi.max_xml")`) | `czi.max_xml` |
| a codec header | 2^16 bytes of a subblock's data | its reads ([§7.4](#74-codec-headers)) (`budget: the codec header of the subblock at <offset> continues past the 65536 bytes read for it (limit "czi.max_header")`) | `czi.max_header` |
| array extent | every dimension of an image's or tile array's shape (`t`, `c` with its samples, `z`, and the stored extent of `y` and `x`) at most 2^31 | shapes | none |

The attachments whose form the convention decodes are read whole, within the run's `bytes_read`
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)), and their values and events held
whatever their number. Every document is then bounded: the root's and each image's by the limits above (`omero`
has at most 64 channels), each tile array's by its fixed members (the
convention [§4.4](#44-tiles)), whatever its number of planes. The tile arrays number at most `N`.

### 7.4 Codec headers

Each is read from the start of the subblock's data `D` (its `n` bytes), within the budget
`czi.max_header` ([§7.3](#73-rejection)): a header that needs more of `D` than the budget refuses
the input. A read past `n` bytes means the subblock has no
coded size ([the convention §3.2](#32-conforming-and-unplaced-subblocks)). They are coding parameters, which the
output may depend on ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), structure only).

- **Zstd1 header:** `D[0]` is 1 (length 1, no packing), or `D[0]` is 3,
  `D[1]` is 1, and `D[2]` gives the hi-lo flag in bit 0 (length 3). Any
  other first bytes, or `n` not more than the header length, give no coded
  size.
- **Zstd frame header**, at the start of the frame (after the Zstd1 header
  for Zstd1): the magic `28 B5 2F FD`, then the frame header descriptor
  byte `h`, with `h` bit 3 (reserved) clear and dictionary flag `h & 3` equal
  to 0; a window descriptor byte when bit 5 (single segment) is clear; then
  the content size field, of 8, 4, 2 or (with single segment) 1 bytes for
  `h >> 6` of 3, 2, 1 and 0 (no field for 0 without single segment, which
  gives no coded size), little-endian, plus 256 for the 2-byte field. The
  subblock has its stored size as coded size when that content size is
  `W × H × q` ([the convention §3.2](#32-conforming-and-unplaced-subblocks)).
- **JPEG:** `D` starts with `FF D8`. Then markers are scanned: at each, one
  or more `FF` bytes and a marker byte `M`; for `M` in `D0`–`D7` or `01`
  nothing follows; otherwise a 2-byte big-endian length `l ≥ 2` and `l − 2`
  bytes. The first `M` in `C0`–`CF` other than `C4`, `C8` and `CC` is the
  frame header: precision (1 byte), height and width (2 bytes each,
  big-endian) and the component count (1 byte). There is a coded size when
  the height and width are at least 1, the component count is the pixel
  type's `p`, and, for JpgFile, `M` is `C0`, `C1` or `C2` and the precision is
  12 for Gray16 and 8 otherwise, or, for lossless JPEG and for JpgFile with
  Gray8 or Gray16, `M` is `C3` and the precision is 2 to 8 for Gray8 and 9 to
  16 for Gray16. A start of scan
  (`DA`) or end of image (`D9`) before the frame header gives none.
- **LZW:** `D[0]` is `80` and the top bit of `D[1]` is clear, so that its first
  code, of 9 bits, most significant bit first, is 256, Clear. Anything else, as
  the other bit order some old TIFF writers used, gives no coded size. The
  stream's decoded size is not stated anywhere short of decoding it.
- **JPEG XR:** `D` starts with `49 49 BC 01`; the `u32` at byte 4 is the
  offset of the image directory: a `u16` count `e` and `e` entries of 12
  bytes (`u16` tag, `u16` type, `u32` count, `u32` value or offset). Of the
  first entries with tags `BC01` (PixelFormat: type 1, count 16, its offset
  giving the 16-byte GUID), `BC80` (ImageWidth) and `BC81` (ImageHeight,
  each of type 3 or 4 and count 1, the value in the first 2 or 4 bytes of the
  value field), all MUST be present. The coded size is
  (ImageWidth, ImageHeight), each at least 1, when the PixelFormat is one the subblock's
  pixel type admits. The pixel formats each pixel type admits are, by the GUID's bytes as
  stored (the common prefix `24 C3 DD 6F 03 4E FE 4B B1 85 3D 77 76 8D C9` and a last byte):

  | pixel type | PixelFormat |
  |---|---|
  | Gray8 | `08` |
  | Gray16 | `0B` |
  | Gray32Float | `11` |
  | Bgr24 | `0C` (24bppBGR) or `0D` (24bppRGB) |
  | Bgr48 | `15` |
  | Bgra32 | `0F` |
  | Bgr96Float | the GUID `8F D7 FE E3 DB E8 CF 4A 84 C1 E9 7F 61 36 B3 27` |

### 7.5 Chunk references

All references are ranges of source 0; this profile has no data sources.
Let `P = o + 32 + L + m` be subblock `i`'s data offset ([the convention §2.4](#24-subblocks)).

<a id="type-czichunk"></a>**`CziChunk`**, the chunk of a subblock of an image's level or a tile
array ([the convention §4.3](#43-image-arrays), [§4.4](#44-tiles)), whose data starts at `P`
and is `n` bytes, of stored width `W` and height `H`: one range, by its codec form:

| part | range | presence | value |
|---|---|---|---|
| the pixels, uncompressed | source range `(0, P, W × H × q)` | optional | when uncompressed without row bands: the single range |
| a band, uncompressed | source range `(0, P + k × b × W × q, min(b, H − k × b) × W × q)` | optional | with row bands of `b` rows ([the convention §4.3](#43-image-arrays)): band `k` of its rows, `b` rows but for the last band of short bands, which has `H − k × b` |
| the zstd frame, Zstd0 | source range `(0, P, n)` | optional | for a Zstd0 subblock |
| the zstd frame, Zstd1 | source range `(0, P + l, n − l)` | optional | for a Zstd1 subblock, `l` its header length |
| the LZW or JPEG stream or JPEG XR file | source range `(0, P, n)` | optional | for an LZW, JPEG, lossless JPEG or JPEG XR subblock |

The references by kind:

- **Image chunks and tiles** ([the convention §4.3](#43-image-arrays), [§4.4](#44-tiles)): each
  is a [`CziChunk`](#type-czichunk) (above), one range of the subblock's data by its codec
  form. Pixels are never copied.
- **`refkv_source`** holds the references to the source's bytes, and, of an input read as a store,
  its source metadata node when it has source metadata
  ([§13](#13-the-sources-bytes)); the profile writes no arrays of its
  own under it.
- **Documents** of `tiles/<n>` are stored so
  that a reader fetches them only when it opens the node ([§8](#8-attributes)):
  there is one per tile position and copy.

### 7.6 Equivalence notes

The hi-lo flag, Zstd frame content size, JPEG frame header, first LZW code and
JPEG XR directory decide whether a subblock is placed, so two producers read them
alike, and only them: a producer MUST NOT decompress a subblock to decide
anything (structure only). A zstd stream that, after a valid frame header,
holds more than one frame or trailing bytes is placed all the same, and
fails when a reader decodes it; a writer of such files is not known. So is an
LZW stream that does not decode to exactly `W × H × q` bytes.

### 7.7 Reading the output

The layout uses two things that are not in every Zarr reader:

- **Clipped levels**, and the levels and tile arrays of short row bands,
  use the zarr-extensions `rectilinear` chunk grid (the
  convention [§4.3](#43-image-arrays), [§4.4](#44-tiles)). zarr-python 3.4 reads them after
  `zarr.config.set({"array.rectilinear_chunks": True})`. Where a reader has
  no rectilinear support, such an array can still be read chunk by chunk.
  Without row bands, the chunk at `y` index `j` and `x` index `i` holds the
  tile of that row and column, of the stored size `(W, H)`, or `W'` wide in
  the last column and `H'` high in the last row; with row bands, it holds the
  band of column `i` that [§4.3](#43-image-arrays) numbers `j`, of the band's height
  (`formats/czi/tests/test_czi_read_back.py` checks both ways).
- **Codecs.** `imagecodecs_jpegxr` (JPEG XR subblocks), `imagecodecs_lzw`,
  `imagecodecs_ljpeg` and `numcodecs.shuffle` (Zstd1 with hi-lo packing) are not
  in the zarr-extensions registry. zarr-python 3 has `numcodecs.shuffle`;
  imagecodecs-zarr (refkv's `images` extra) has the others. The Neuroglancer
  fork refkv's viewer uses decodes them all, and `imagecodecs_jpeg` for `uint8`
  alone, so it refuses a Gray16 array of 12-bit JPEG. Files with these codecs
  are accepted, not rejected: their chunks are the subblocks' bytes, so the
  archive is complete whatever a reader supports. Their registration is a
  follow-up.

### 7.8 Measured cost

On the public corpus (`formats/czi/conformance/corpus.txt`, 24 files
of 1 MB to 2.1 GB), the Python reference makes about one range request per
subblock (2 KiB at its segment, which holds its header, and usually its
metadata and codec header; ranges less than 16 KiB apart are merged into
reads of up to 1 MiB), plus the metadata XML and the attachment headers:
498 requests and 1.7 MB read for a 505 MB slide of 481 subblocks, 31
requests for a 5.9 MB line scan of 3575 subblocks. The archives are 29 KB
to 1.7 MB; no document exceeds 1.9 KB. Details per file are in
[revision 18 of the revision log](https://github.com/d-v-b/refkv/blob/history/zarrify-revisions/spec/history/virtualize/REVISIONS.md#revision-18-the-zeiss-czi-profile).

### 7.9 Several files

An image may lie in several files, `name.czi` (the **master**) and `name(1).czi`, `name(2).czi`, ...
(its **parts**). The format records neither the files' names nor how many there are, and a writer
may say which part a file is in more than one way. The rules are those of
[spec/zarrify.md §1.9](../../spec/zarrify.md#19-sources-beside-the-input), and this is the profile's sibling
table:

| what | it says |
|---|---|
| form | on demand. A file whose bytes call for no part is a file input, whose output has no `parts` |
| names | derived: for part `p` of `<base>.czi`, `<base>(<p>).czi`, then `<base> (<p>).czi` when that is absent. A key not ending in `.czi` (in any case) is all `<base>`, and its parts' keys end in `.czi` |
| probes | one key at a time, from `p` = 1, each spelling in turn. Up to the highest part an entry of the master names, each required: `the file "<key>" does not exist`, the key in its first spelling. Past that, only while the file is **short** (below), ending at the first absent part, or when it no longer is. A file that is not short and names no part costs no probe |
| identity | either the file's PrimaryFileGuid is the master's FileGuid and its FilePart is `p`, or it is **its own primary**, PrimaryFileGuid its own FileGuid and FilePart 0, with at least one `A1` attachment entry, all of them naming FilePart `p`, and with the `Name` and the `CreationDate` of the XML's `Information/Document` the master's, each where both have it. Else: `the file "<key>" is not part of this image` |
| order | first use |
| reads | each file as [§7.2](#72-structures-and-the-walk) reads a file, one after the other, the master's XML alone giving the image's values ([§2.7](#27-the-metadata-xml)) |

**Short.** A file is short when its directory has fewer planes or tiles than its metadata XML says
the image has, which reads `Information/Image`'s `SizeC`, `SizeZ`, `SizeT`, `SizeS`, `SizeB`,
`SizeH`, `SizeI`, `SizeR`, `SizeV` and `SizeM`, the first of each. Of the entries with an X and a Y
whose Size is their StoredSize (a pyramid's are not):

- its **planes** are the distinct values of the Starts of the letters other than M whose size the XML
  gives (0 for an entry without the letter), of which it says the product of those sizes;
- its **tiles** are the distinct Starts of M, of which it says `SizeM`.

XML that gives neither says nothing, and no such file is short, whatever is missing. The entries of
the master and of the parts read so far all count. On the 24 files of the public corpus
(`formats/czi/conformance/corpus.txt`) the one file this finds short is the master of a set of four,
`Image_1_2023_08_18__14_32_31_964.czi` of [Zenodo record 19047136](https://zenodo.org/records/19047136),
whose XML gives `SizeM` 4 and whose directory has M 0.

A file short of planes with no parts, such as an acquisition that stopped early, is therefore
probed for part 1 in both spellings, and is a file read as a store whose only object is the named
file, with an empty `parts`: its image is the same, its source a `url` source, and its bytes are at
`refkv_source/objects/<k>`, not `refkv_source/file` ([§13](#13-the-sources-bytes)).

**Entries.** A directory entry of the master naming FilePart `p`, above 0, is of a subblock in part
`p`, at its FilePosition there; entry `i`'s other checks ([§2.3](#23-the-subblock-directory)) are
made in the master. A part's own directory, when its SubBlockDirectoryPosition is not 0, has entries
of that part: a FilePart of 0 there means the part, since the field may be reserved, and any other but
`p` is rejected, `directory entry <i> is in FilePart <n>`, as a negative one is anywhere. A subblock
the master and the part both name is described once, the second name an alias, and placed once. A
subblock's copy of its entry agrees ([§3.2](#32-conforming-and-unplaced-subblocks)) with an entry of a
part or of the master naming it, whatever FilePart each names.

A part with no directory has as its entries those the master names and, when it names none there or
the file is still short, the subblocks a walk ([§7.2](#72-structures-and-the-walk), step 6) finds, one
read of 1 KiB a segment: each `ZISRAWSUBBLOCK` segment of at least 256 bytes that no entry of the master
names, its copy of its entry taken as the entry and held to the same checks. A
`ZISRAWSUBBLOCK` segment in a file with a directory that no entry names is not placed, as in a file
input.

**Attachments.** An `A1` entry's FilePart has the same meaning in a part as a directory entry's. In a
file with attachment entries that name other parts, each such attachment is not read, the part it
names is required, and that part's walk describes the segment. A file whose `A1` entries, at least one,
all name one part `p`, above 0, is that part, as ZEN's Lightsheet writes, even when its file header's
FilePart is 0.

**Placement.** The subblocks of all the files are placed as one image's
([§3](#3-placement)), in the order of the master's entries, then each part's in turn, those the
master named first. The hierarchy's `source.url` is the named file's object URL
([§8](#8-attributes)), and the root's `parts`
([§5.1](#51-the-root)) lists every part's key, in order.

**The input.** A file with a FilePart other than 0, or whose attachment entries say it is a part, is
rejected as an input, its message naming the master from its own name:
`name(1).czi is part 1 of the file name.czi: zarrify that one`. When its name has no number in
parentheses the message says `of another file`. A negative FilePart is rejected: `FilePart -1 is
negative`.

**Bounds.** An entry naming a part above 2^16 is refused before anything is probed: the parts are
files beside the named one, so this is refkv's budget `files`, which a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)) (`budget: the input names more than
65536 files (limit "files")`). A part with no directory is walked within the budget `czi.max_walk`
of [§7.3](#73-rejection).

### 7.10 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the file: what it found of the file's known structures,
in CZI's own terms, for a projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). Its JSON Schema is
[czi/description.json](description.json). It holds none of an output's decisions: which subblocks
are placed ([§3.2](#32-conforming-and-unplaced-subblocks)), the series, layers and levels
([§3.3](#33-series)–[§3.5](#35-regular-levels)), the images and tile arrays with their axes, data
types, codecs, chunks and row bands ([§4](#4-output)), the scales, units and position, the `omero`
and the root's source metadata ([§5](#5-source-metadata)) are the projection's, which makes them,
and the image's checks ([§7.3](#73-rejection): the levels, images, translation and extent limits),
from the description as refkv's plan of the image. Of an image across files
([§7.9](#79-several-files)), the description is the named file's, with `named_key` and `files`.

It is a JSON object with these members:

| member | value |
|---|---|
| `size` | the file's size in bytes |
| `given` | of a part ([§7.9](#79-several-files)), how many of `entries`, first, are the named file's entries of the part's subblocks; else 0 |
| `named_key` | of an image across files, the named file's key |
| `files` | of an image across files, each part's `key` and `description` (a description of this form), in order; their elements are the store IR's |
| `ignored` | of an image across files read from a listed store, the keys the listing ignored ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)), in ascending order of their UTF-8 bytes; absent when there are none |
| `file_header` | the file header's fields ([§2.2](#22-the-file-header)): `major`, `minor`, `primary_file_guid` and `file_guid` (as text, in the form of [§2.2](#22-the-file-header)), `file_part`, `directory_position`, `metadata_position`, `update_pending` and `attachment_directory_position` |
| `segments` | the segments the profile read ([§2.1](#21-segments)), in file order, each `offset`, `id` (its bytes up to the first NUL when the rest are NUL, else all 16 escaped), `allocated_size`, `used_size` (the field, 0 kept) and `referenced` (false of one the walk found, [§7.2](#72-structures-and-the-walk)) |
| `directory` | the subblock directory's `position` and `entry_count` ([§2.3](#23-the-subblock-directory)); null without one |
| `entries` | the directory's entries, in order (of a part, after the named file's entries of its subblocks; of a part with no directory, the subblocks its walk finds, each copy of its entry taken as the entry), each an object below |
| `metadata` | the metadata segment ([§2.5](#25-the-metadata-segment)): `position`, `xml_size`, `attachment_size`, `xml` (the XML's IR element, null when it has none) and `values`, below; null without one |
| `attachments` | the attachment directory ([§2.6](#26-attachments)): `position`, `entry_count` and `entries`, each an object below; null without one |

An entry is an object:

| member | value |
|---|---|
| `element` | its IR value (`directory/entries/<i>`, [formats/czi/source-model.md](source-model.md#elements)); null of an entry the file's IR holds no value of (one the named file gives a part, or a copy a part's walk finds) |
| `schema`, `pixel_type`, `file_position`, `file_part`, `compression`, `pyramid_type` | its fields ([§2.3](#23-the-subblock-directory)), the pyramid type its byte 22 |
| `dimensions` | its dimension entries, in order, each `dimension` (the letter), `start`, `size`, `start_coordinate` and `stored_size` |
| `subblock` | its subblock ([§2.4](#24-subblocks)), below; null of an entry of the named file whose subblock is in a part |

A subblock is an object:

| member | value |
|---|---|
| `element` | its segment's IR struct, the key of its stored array ([formats/czi/source-model.md](source-model.md#elements)): one struct for every entry that names the segment |
| `metadata_size`, `attachment_size`, `data_size` | its sizes |
| `header_length` | its header length `L` |
| `agrees` | whether its copy of its entry agrees with the entry; null of an entry that names a segment an earlier entry named, whose copy is not compared |
| `stream` | where its copy agrees and its data is what the entry says ([§7.4](#74-codec-headers)), the image the data holds: `width` and `height`, as its codec header gives them (an uncompressed, LZW or Zstd0 stream's are the entry's stored size), with, of a JpgFile stream, `lossless`, whether its frame is lossless, and, of a Zstd1 stream, `hilo`, whether its header says hi-lo packing, and `header_size`, its header's bytes; else null |
| `data` | the IR element of its pixels ([formats/czi/source-model.md](source-model.md#elements)); null without a `stream`, and of an entry that names a segment an earlier entry named |

`values` holds the values [§2.7](#27-the-metadata-xml) reads, as it reads them, before any
conversion: `px`, `py` and `pz` (in meters), `inc` (in seconds) and `bits`; `info` and `display`,
the info and display channels, in order, each `name`, `color`, `bits`, `low` and `high` (null where
the channel has none); `scenes`, each scene's `index` and `name`, in the order first found; `sizes`,
the first `Information/Image/Size<letter>` that is an integer of each letter [§7.9](#79-several-files)
reads, by its letter; and `document`, the `Name` and `CreationDate` of `Information/Document`, as
`name` and `creation_date`. A value of no element is null, or an empty list or object; every value is
so of an XML [§2.7](#27-the-metadata-xml) does not read.

An attachment entry is its `schema` and, of an `A1` entry, its `file_position`, `file_part`,
`content_guid` (as text), `content_file_type` and `name`, these two without their trailing NULs as
text values ([§12](#12-source-metadata-as-json)), bytes after an earlier
NUL kept.

What the projection makes from it, as refkv's plan: the placed subblocks are those of the entries,
the named file's and then each part's, whose `subblock` has `agrees` true and a `stream` and a
`data`, each a cell of its `stream`'s coded size; the root's `version`, GUIDs, `file_part` and
`update_pending` are the named file's `file_header`'s, and its `parts` the keys of `files`; the
summary's `subblocks` counts the entries with a `subblock`.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 8. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's CZI profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in this
convention, the image groups whose series key has a dimension, every tile array, and
`refkv_source` of an input read as a store, when it has source metadata ([§1](#1-declaration)). A
node that declares it has, in its attributes, the members of a
<a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the CMO of [§1](#1-declaration) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on any other node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "czi", "version": N, "source": {"url": "<U>"}, "czi": S}
```

and on any other node `{"czi": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content the convention specifies ([§1](#1-declaration),
[§5](#5-source-metadata)): what the source's header or metadata holds for that node, translated by
[§12](#12-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"czi"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"czi"` | object | optional | `S`, the root's source metadata, a [`CziRoot`](#type-cziroot); present only when `S` has at least one member |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"czi"` | object | required | `S`, the node's source metadata, which has at least one member |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the source: of the file for a file input, and of the named file for a file read as a store ([§7.9](#79-several-files)) |
| `size` | integer | optional | `Z`, the file's size in bytes, after `url`: present for a file input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and for no file read as a store ([§13](#13-the-sources-bytes)) |

There are no other members. The property holds no time and nothing about the program that made
the hierarchy, so that two conforming producers make equivalent hierarchies from the same source. A
separate convention records the program, on the root only: [spec/provenance.md](../../spec/provenance.md),
whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else; that layout is what a producer of the
format writes. A reader ignores the members it does not know, and the convention's JSON Schema
accepts them without checking them.

**The source metadata node.** The group `refkv_source`, a child of the root, is the source
metadata node. It declares the convention, with its own source metadata, when it has any, and in
this convention holds no arrays. OME-NGFF readers ignore it. Producers SHOULD store its documents
so that a reader fetches them only when it opens the node (refkv writes them with the chunks, not
with the documents read when an archive is opened). The node's `zarr.json` exists only when it has
source metadata (an input read as a store's `empty` keys, [§13](#13-the-sources-bytes)). The
references to the source's bytes are under it too, as keys that are not nodes
([§13](#13-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§10](#10-images)) | the images, and the collection's root and `OME` group |
| `zarr_conventions` | [`Declaration`](#type-declaration) | nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 9. Arrays

Every array's `zarr.json` is the JSON object below, but that a clipped level, and a level or tile
array of short row bands, has the zarr-extensions `rectilinear` chunk grid, a
[`CziRectilinearGrid`](#type-czirectilineargrid) ([§4.3](#43-image-arrays)), and that an array of
`complex64` has the fill value `[0.0, 0.0]`. The object:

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
| `data_type` | string | required | a Zarr v3 data type, which [§3.1](#31-pixel-types-and-codecs) gives |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis (or, for a clipped level and a level or tile array of short row bands, the `rectilinear` grid of [§4.3](#43-image-arrays)) |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or array of number | required | `0`, or `[0.0, 0.0]` for `complex64` |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}`, but a tile array's, a [`Declaration`](#type-declaration) with its source metadata ([§8](#8-attributes), [§4.4](#44-tiles)) |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json` (an image's is an
[`ImageGroup`](#type-imagegroup), [§10](#10-images)):

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `{}` (`tiles`), or the members this convention gives: the root's a [`CollectionRoot`](#type-collectionroot), with a [`Declaration`](#type-declaration), `OME`'s a [`SeriesGroup`](#type-seriesgroup) ([§10](#10-images)), and `refkv_source`'s a `Declaration` ([§8](#8-attributes)) |

This document names its arrays' types, [`CziLevelArray`](#type-czilevelarray) and
[`CziTileArray`](#type-czitilearray), after this one, by the members they give (`shape`,
`data_type`, `chunk_grid`, `fill_value`, `codecs`, `dimension_names` and `attributes`); the members
they do not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that order: `t` (time), `c`
(channel), `z`, `y`, `x` (space). `y` and `x` are always present; [§4.2](#42-images) says when the
others are.

**Codecs.** `codecs` is built from these, in the order of their step: at most one codec of each
step, and always one of step 2.

| step | codec | when |
|---|---|---|
| 1 | `{"name": "transpose", "configuration": {"order": [...]}}` | a chunk's bytes hold the channel axis last ("interleaved"). `order` lists the array's axis indices in stored order: every axis except `c` in array order, then `c` |
| 2 | `{"name": "bytes"}` (no `configuration`) | a 1-byte data type |
| 2 | `{"name": "bytes", "configuration": {"endian": "little"}}` | a larger data type |
| 2 | `{"name": "imagecodecs_jpeg"}` | JPEG: one complete JPEG stream per chunk, ISO/IEC 10918-1 with the JFIF/Adobe color conventions, decoding to the chunk's `[y, x]`, or, when interleaved, to `[y, x, c]`, after which `transpose` applies |
| 2 | `{"name": "imagecodecs_ljpeg"}` | lossless JPEG: one complete JPEG stream per chunk, ISO/IEC 10918-1's lossless process (SOF3, predictors 1 to 7), its samples stored without a color transform, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG |
| 2 | `{"name": "imagecodecs_jpegxr"}` | JPEG XR: one JPEG XR file per chunk, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG ([§3.1](#31-pixel-types-and-codecs)) |
| 3 | `{"name": "numcodecs.shuffle", "configuration": {"elementsize": 2}}` | the bytes are 2-byte elements shuffled, byte 0 of every element and then byte 1 ([§3.1](#31-pixel-types-and-codecs): Zstd1 with hi-lo packing) |
| 4 | `{"name": "imagecodecs_lzw"}` | the bytes are TIFF LZW streams (TIFF 6.0 §13: codes packed most significant bit first, with the "early change"), each decoding whole to exactly the chunk's bytes |
| 4 | `{"name": "zstd", "configuration": {"level": 0, "checksum": false}}` | the bytes are Zstandard frames |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own (and its names for numcodecs' codecs) or imagecodecs-zarr's. This table
lists them, one row per codec, by name:

| codec | whose name | its Python package |
|---|---|---|
| `bytes` | zarr-python | zarr-python |
| `imagecodecs_jpeg` | imagecodecs-zarr | imagecodecs-zarr |
| `imagecodecs_jpegxr` | imagecodecs-zarr | imagecodecs-zarr |
| `imagecodecs_ljpeg` | imagecodecs-zarr | imagecodecs-zarr |
| `imagecodecs_lzw` | imagecodecs-zarr | imagecodecs-zarr |
| `numcodecs.shuffle` | zarr-python | zarr-python |
| `transpose` | zarr-python | zarr-python |
| `zstd` | zarr-python | zarr-python |

The convention names no codec of refkv's own. refkv's `images` extra installs imagecodecs-zarr.

## 10. Images

An image is a group whose `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M}}`, where `M` is the OME-NGFF 0.5
object below. The image's other attributes are those of [§8](#8-attributes) (the convention's
declaration and property), when it declares the convention, and no other member is allowed. `M` is:

```json
{
  "version": "0.5",
  "multiscales": [{
    "name": "...",
    "axes": [{"name": "t", "type": "time", "unit": "second"}, ...],
    "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [...]}, {"type": "translation", "translation": [...]}]}, ...]
  }]
}
```

Its types, from the group's document down:

<a id="type-imagegroup"></a>**`ImageGroup`**, an image's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `ome`, an [`OmeImage`](#type-omeimage), and, when the image declares the convention (its series key has a dimension, [§1](#1-declaration)), the members of a [`Declaration`](#type-declaration) |

<a id="type-omeimage"></a>**`OmeImage`**, `M`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`Multiscale`](#type-multiscale) | required | one multiscale |
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`, only where [§4.3](#43-image-arrays) says so (**omero**: at most 64 channel indexes) |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | optional | present only when [§4.2](#42-images) gives one (the scene name) |
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's arrays, in their order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | the pyramid levels, full resolution first ([§3.5](#35-regular-levels)) |

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"t"`, `"c"`, `"z"`, `"y"` or `"x"` (**Axes**, [§9](#9-arrays)) |
| `type` | string | required | `"time"` for `t`, `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | an OME-NGFF unit ([§11](#11-units)), only when [§4.3](#43-image-arrays) gives one (**Scale and translation**) |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"`, `"1"`, ... in order |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), followed by a [`Translation`](#type-translation): in this convention every level has both ([§4.3](#43-image-arrays)) |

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
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per channel index, as [§4.3](#43-image-arrays) gives them |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present when [§4.3](#43-image-arrays) gives the channel a window: for `uint8` and `uint16` |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

**A collection.** A CZI file holds an image per series with a level ([§3.3](#33-series),
[§3.5](#35-regular-levels)), laid out as a **bioformats2raw collection** (the OME-NGFF 0.5
`bioformats2raw.layout`), whose <a id="table-collection"></a>entries are:

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`CollectionRoot`](#type-collectionroot) | the root, which declares the convention ([§8](#8-attributes)) |
| `OME/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`SeriesGroup`](#type-seriesgroup) | the list of the images |
| `<k>/zarr.json` | group | [`ImageGroup`](#type-imagegroup) | image `k`, numbered from 0 |

`<k>` is an image's index in decimal. Where the convention lays out no image (no series has a
level, [§4.1](#41-the-hierarchy)), the root has no `ome` member and there is no `OME` group.

<a id="type-collectionroot"></a>**`CollectionRoot`**, the root's attributes:

| member | type | presence | value |
|---|---|---|---|
| `ome` | object | optional | `{"version": "0.5", "bioformats2raw.layout": 3}`, present when the collection has an image |
| `zarr_conventions`, `refkv_zarrified` | | required | a [`Declaration`](#type-declaration) |

<a id="type-seriesgroup"></a>**`SeriesGroup`**, `OME/zarr.json`'s attributes; it declares no convention:

| member | type | presence | value |
|---|---|---|---|
| `ome` | object | required | `{"version": "0.5", "series": [...]}`, `series` the images' paths, `"0"`, `"1"`, ..., in order |

## 11. Units

The convention's units are the OME-NGFF units `micrometer` and `second`, which
[§4.3](#43-image-arrays) gives the axes (**Scale and translation**); it maps no unit symbol of the
source.

A **length** converts from one unit to another by the units' sizes in meters: micrometer 1e-6,
meter 1. A value `v` in unit `a` is `v × (size(a) / size(b))` in unit `b` (the division first), so
a pixel size of the metadata XML, in meters, is `v × (1 / 1e-6)` micrometers.

**Translations.** The convention places each level of an image in space, in CZI's global pixel
frame, with the translation [§4.3](#43-image-arrays) gives that level (**Scale and translation**),
which is 0 for every axis but `y` and `x`.

## 12. Source metadata as JSON

[§5](#5-source-metadata), [§4.2](#42-images) and [§4.4](#44-tiles) list, for each node, the
source's fields and how each becomes a member of `S`. Unless they say otherwise:

- **Names.** A field's member is named as the section names it, and members appear in the order the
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
  | a name taken from the source | <a id="type-name"></a>`Name` | a string, read as a text value is but without the tag: UTF-8 if valid, else ISO 8859-1 |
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
exactly. Where the convention reads an integer from decimal text, it reads it within the range CZI
declares for the value, or, where CZI declares none, within a range the convention sets and says
(an integer of the metadata XML is at most 2^53 − 1, [§2.7](#27-the-metadata-xml)): an integer
outside that range is no value of the format, and the convention reads it as it reads text that is
not a number. An integer of the source's binary fields is within its field's width.

These rules apply to values the convention translates from the source's bytes; it copies no JSON
document of the source.

## 13. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by CZI's own
specification. Which entries hold them depends on the input
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§1.8](../../spec/zarrify.md#18-files-read-as-stores)):

- **A file.** The entry `refkv_source/file` is a reference whose single range is `(0, 0, Z)`, the
  whole file, `Z` its size, and the root's [`Source`](#type-source) has the member `size`, `Z`.
  There is no such entry when `Z` is 0.
- **A file read as a store** ([spec/zarrify.md §1.8](../../spec/zarrify.md#18-files-read-as-stores),
  [§7.9](#79-several-files)), whose objects are then the files it found, the named one and those
  the profile probed for, read or not. Every object whose size `s` is not 0, and that no other entry
  of the hierarchy references whole (by a range of that object from 0, of `s` bytes), is the entry
  `refkv_source/objects/<k>`, `k` its key escaped (below), a reference whose single range is the
  whole object. The keys of the objects of size 0 are the member `empty` of `refkv_source`'s source
  metadata ([§8](#8-attributes)), in ascending order of their UTF-8 bytes, present only when it is
  not empty. So every object is referenced whole, in one range, by an entry, or named in `empty`.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node ([§8](#8-attributes)), present when it has source metadata: its `empty` member, when present |
| `refkv_source/file` | object | the reference `(0, 0, Z)` | a file's bytes, whole; present when `Z` is not 0 |
| `refkv_source/objects/<k>` | object | the reference `(i, 0, s)`, `i` the object's source | an object of a file read as a store that no other entry references whole, and whose size `s` is not 0 |

**Escaping.** A last segment that a Zarr reader would take for a node's document does not end a key
under `refkv_source/objects/`: when the last segment of `k` is `zarr.json`, `.zarray` or `.zgroup`
followed by any number (zero included) of `~`, one `~` is appended to it. So `zarr.json` is kept at
`refkv_source/objects/zarr.json~`, `a/.zgroup` at `refkv_source/objects/a/.zgroup~`, and
`zarr.json~` at `refkv_source/objects/zarr.json~~`. The escape is one to one: a key whose last
segment is one of these names followed by at least one `~` is the object's key with one `~`
removed, and every other key is the object's. No Zarr v3 or Zarr v2 reader then opens a node under
`refkv_source/objects/`, and none opens one at `refkv_source/file`.

**Checking the source** (informative). The source an archive references may change after it is made:
a file re-published under one name, a part replaced. The source table pins each of these references'
sources ([spec/refkv.md §5.1](../../spec/refkv.md#51-pins)): a file input's with its size, and its strong
ETag when every response gave the same one ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)); a file
read as a store's objects with their sizes alone ([spec/zarrify.md
§1.8](../../spec/zarrify.md#18-files-read-as-stores)). A reader that reads any range of a pinned source, a
chunk's or this entry's, fails rather than return the bytes of a source whose pin no longer holds;
but a size pin does not tell apart two objects of one size. **An object pinned by its size alone and
replaced by another of the same size is detected only in an archive made with checksums**
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), **Checksums**), which carries the CRC-32C of each
referenced range, `refkv_source/file`'s and each `refkv_source/objects/<k>`'s among them: reading
that entry whole checks the whole file, or object, against the bytes the archive was made from,
which a size pin does not, and which no ETag gives for a local file or for a server that sends none.
refkv's `refkv.build.read_source`, which re-parses a file input for what the convention does not
present, compares the file's size with the one the root records. To detect such a replacement, make
the archive with checksums.

These entries are references, not nodes.
