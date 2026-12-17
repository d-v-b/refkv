# LIF

The Zarr layout of a Leica LIF file (the Leica Image File that LAS X and LAS AF write,
versions 1 and 2), of a Leica object file (LOF), of a LIF extension file (LIFEXT) and of a LAS X
project of XLEF, XLCF, XLIF and XLLF documents ([§8](#8-las-x-documents)), and the translation of
their XML into JSON. The rules every refkv convention may follow that this one follows are stated
for it in [Part 3](#part-3-the-conventions-general-rules). How refkv produces this layout as a reference store is the LIF profile,
[Part 2](#part-2-the-profile) below, cited as "the profile §n".

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `b099ab1f-f9d4-4276-9006-9ff1193a34b2` ·
Schema: [schema.json](schema.json)

Changes: [changes/lif/](changes/), one file per change.

Added 2026-10-25.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§15](#15-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is on the source metadata node ([§10](#10-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

This convention gives a layout only to the files that meet its requirements. Where it says
that "the input is rejected", or that something MUST hold, a file that fails has no layout
under this convention, and the profile rejects it.

For LIF, the two requirements above mean: every block the file holds (the XML header, every memory block with its ID and
data, those of no image included) and the bytes after the last block can be rebuilt from the
hierarchy, byte for byte (it references the source's bytes, [§15](#15-the-sources-bytes)); each image's elements of
the XML, its dimensions and channels, are on its group as JSON; and no document grows with the
number of planes: an image's documents grow with its dimensions and channels only, which the
profile bounds ([the profile §7.3](#73-rejection)).

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)), a
bioformats2raw collection ([§12](#12-images), whose
[entries](#table-collection) these rows refine) of the images' fields, one
series each:

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`CollectionRoot`](#type-collectionroot) | the root ([§4.1](#41-the-hierarchy)) |
| `zarr.json#/attributes/ome` | attribute | `{"version": "0.5", "bioformats2raw.layout": 3}` | when the file has a series; absent for a file without images (only folders, or FLIM data), which then has no `OME` group |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"lif"`, `version` the convention's version, `source.url` the file's URL, or a project's named document's object URL; `source.size` a file's size, not a project's |
| `zarr.json#/attributes/refkv_zarrified/lif` | attribute | [`LifRoot`](#type-lifroot) | the root's source metadata ([§5.1](#51-the-root)) |
| `OME/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`SeriesGroup`](#type-seriesgroup) | when the file has a series: `series` `"0"`, `"1"`, ..., one per series |
| `<s>/zarr.json` | group | [`ImageGroup`](#type-imagegroup) | series `s` ([§4.2](#42-images)) |
| `<s>/zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | `M`: one level, the array `0`, with `name`, scales and `omero` as [§4.2](#42-images) says, and no translation |
| `<s>/zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration): every image group declares the convention |
| `<s>/zarr.json#/attributes/refkv_zarrified` | attribute | [`NodeProperty`](#type-nodeproperty) | |
| `<s>/zarr.json#/attributes/refkv_zarrified/lif` | attribute | [`LifImage`](#type-lifimage) | the series' source metadata ([§5.2](#52-the-images)) |
| `<s>/0/zarr.json` | array | [`LifArray`](#type-lifarray) | the series' array ([§4.3](#43-image-arrays)); attributes `{}` |
| `<s>/0/c/<coords>` | chunk | [`LifChunk`](#type-lifchunk) | a band of a plane ([§4.3](#43-image-arrays)); every chunk is present |
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node of a LAS X project ([§8](#8-las-x-documents)), when it has source metadata: `{"empty": E}`, present when a file read is empty ([§15](#15-the-sources-bytes)); the convention writes no arrays of its own under `refkv_source` |
| `refkv_source/file` | object | [the reference `(0, 0, Z)`](#table-source) | a LIF, LOF or LIFEXT file's bytes, whole, `Z` its size; present when `Z` is not 0 ([§15](#15-the-sources-bytes)) |
| `refkv_source/objects/<k>` | object | [the reference `(i, 0, s)`](#table-source) | of a LAS X project, each document and LOF read ([§8.2](#82-the-siblings)) whose size is not 0 and that no other entry references whole, `k` its key escaped ([§15](#15-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<s>` | a series' index, in decimal, from 0: image 0's fields in order, then image 1's, and so on ([§4.1](#41-the-hierarchy)) |
| `<coords>` | the chunk's coordinates along the array's axes, in decimal, one key segment each: `<t>/<c>/<z>/<j>/0`, each of `t`, `c` and `z` only for the axes present (so it stands for two to five segments); `j` the band |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with the source metadata of
[§5.1](#51-the-root) as the member `"lif"`, and so does `refkv_source` when it has source metadata,
of a LAS X project ([§15](#15-the-sources-bytes)). Its CMO is:

```json
{
  "uuid": "b099ab1f-f9d4-4276-9006-9ff1193a34b2",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/lif/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/lif/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a LIF source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO, with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"b099ab1f-f9d4-4276-9006-9ff1193a34b2"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/lif/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-lif-v<N>/formats/lif/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/lif/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-lif-v<N>/formats/lif/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a LIF source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, and what the URLs of each name, are those of
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**.

Every image group ([§4.2](#42-images)) declares it too, with `{"lif": S}`, `S` its source
metadata ([§5.2](#52-the-images)), a [`LifImage`](#type-lifimage). No other node declares it:
not the image arrays, nor `OME`.

## 2. The source

All integers are little-endian, `u8`, `u32` and `u64` unsigned. Offsets are from the start of
the file.

### 2.1 Blocks

A LIF file is a sequence of **blocks**. The first, at offset 0, is the **header block**:

| bytes | field |
|---|---|
| 0–3 | `u32` test value `0x70` |
| 4–7 | `u32` length (not read; writers set it to `2c + 5`) |
| 8 | `u8` magic byte `0x2A` |
| 9–12 | `u32` `c`, the XML header's characters |
| `2c` bytes from 13 | the XML header ([§2.2](#22-the-xml-header)), UTF-16LE |

The test value and the magic byte MUST be these, and the XML header MUST lie within the file.

After it come the **memory blocks**, from offset `13 + 2c`. A memory block is its **fixed
part** of `H` bytes, then its **ID** and its **data**. The data size `D` is a `u32` in a file of
version 1 and a `u64` in one of version 2 ([§2.2](#22-the-xml-header)), so `H` is 18 or 22 (a
LIFEXT file's is a `u64` whatever its version, [§2.6](#26-lifext-files)):

| bytes, version 1 | bytes, version 2 | field |
|---|---|---|
| 0–3 | 0–3 | `u32` test value `0x70` |
| 4–7 | 4–7 | `u32` length (not read) |
| 8 | 8 | `u8` magic byte `0x2A` |
| 9–12 | 9–16 | the data size `D` |
| 13 | 17 | `u8` magic byte `0x2A` |
| 14–17 | 18–21 | `u32` `m`, the ID's characters |
| `2m` bytes from 18 | `2m` bytes from 22 | the **ID**, UTF-16LE |
| `D` bytes from `18 + 2m` | `D` bytes from `22 + 2m` | the **data** |

Memory block `i` is the `i`-th the **walk**
finds ([the profile §7.2](#72-reading)), from 0, in file order. Bytes after the last block are
the **tail**.

### 2.2 The XML header

The XML header's bytes MUST be well-formed UTF-16LE (a code unit of an unpaired surrogate
rejects the input); its text is read by the tag scan of [the TIFF convention §3](../tiff/spec.md#3-ome-xml)
(skipped sections, tags, and attribute values with their references decoded), and its tags
nest into elements as [the CZI convention §2.7](../czi/spec.md#27-the-metadata-xml) says: an element's
**children** are those opened while it is the innermost open one, and the **root** is the first
element at depth 0, self-closing or not. Elements are named by their local name. A path `A/B` names an element's
first child `A` and that child's first child `B`.

The root MUST be named `LMSDataContainerHeader`, or `LMSDataContainerEnhancedHeader` in a LIFEXT
file ([§2.6](#26-lifext-files)), and its attribute `Version` MUST be an integer, 1 or 2: the file's
**version**, which gives the width of the memory blocks' data sizes. An XML header whose text is
`LMS_Object_File` is a Leica object file's (LOF): its XML is elsewhere ([§2.5](#25-leica-object-files)).

An attribute's **integer** is its value with whitespace removed from both ends, one or more
digits of a value at most 2^53 − 1; its **decimal** is that value when it matches the decimal of
[the CZI convention §2.7](../czi/spec.md#27-the-metadata-xml) and is finite.

### 2.3 Images

The **elements** are the elements named `Element` in the root's subtree, in document order:
the file's own, its folders, and its images. An **image** is an element with a path
`Data/Image`; the images are numbered `k` from 0 in document order. An element with no image,
such as a folder, or FLIM data (`Data/SingleMoleculeDetection`), has no layout: its memory
block is in the file's bytes only ([§15](#15-the-sources-bytes)).

An image's **path** is the attribute `Name` of each element from the file's own element to the
image, in that order (an element without one: `null`). Its memory block is named by the
attribute `MemoryBlockID` of its first child `Memory`, which MUST be present: the memory block
whose ID's code units are the attribute value's ([§2.1](#21-blocks)). Exactly one memory block
MUST have that ID, and two images MUST NOT name one block. (LAS X gives elements without data,
such as folders, IDs it writes no block for, or the ID of one block of size 0; they name no
image's block.)

### 2.4 Dimensions and channels

An image's **dimensions** are the children `DimensionDescription` of its
`Data/Image/ImageDescription/Dimensions`, 1 to 16 of them, in document order; its **channels**
the children `ChannelDescription` of `Data/Image/ImageDescription/Channels`, 1 to 1024. The upper
bounds are budgets, which a caller raises ([§7.3](#73-rejection)).

A dimension's attributes:

| attribute | value |
|---|---|
| `DimID` | MUST be an integer (below) |
| `NumberOfElements` | MUST be an integer, at least 1 |
| `BytesInc` | MUST be an integer: the bytes from one element to the next |
| `BitInc` | when present, MUST be the integer 0 (bit-packed data cannot be referenced as bytes) |
| `Origin` | its first element's position |
| `Length` | the distance from its first element to the last |
| `Unit` | their unit |

A dimension of one element is **unused**; the others are **used**, and no two used dimensions
MUST have one `DimID`.

A channel's attributes:

| attribute | value |
|---|---|
| `DataType` | MUST be an integer: 0, unsigned integer; 1, floating point |
| `Resolution` | MUST be an integer: bits, 1 to 64; more than 8 for a float |
| `BytesInc` | MUST be an integer: where its samples start |
| `BitInc` | when present, MUST be 0 |
| `ChannelTag` | names its color: 0 gray, 1 red, 2 green, 3 blue |
| `LUTName` | names its color |

A dimension's `DimID` gives its axis:

| `DimID` | dimension | axis |
|---|---|---|
| 1 | X | `x` |
| 2 | Y | `y` |
| 3 | Z | `z` |
| 4 | T | `t` |
| 5, 9 | emission, excitation wavelength | a field ([§3.3](#33-axes-and-fields)) |
| 6, 7, 8, 11 | rotation, XT slices, T slices, loop | a field |
| 10 | mosaic tile (LAS X's stage position) | a field: a tile ([§4.4](#44-mosaics)) |
| other | | a field |

### 2.5 Leica object files

A **LOF** holds one memory block, of one element, and its XML after the data. Its header block
([§2.1](#21-blocks)) has the XML text `LMS_Object_File` (15 characters), so that what follows it, from
offset `h = 13 + 2 × 15 = 43`, is:

| bytes from `h` | field |
|---|---|
| 0 | `u8` magic byte `0x2A` |
| 1–4 | `u32` a version (LAS X writes 1) |
| 5 | `u8` magic byte `0x2A` |
| 6–9 | `u32` a second version (LAS X writes 0) |
| 10 | `u8` magic byte `0x2A` |
| 11–18 | `u64` the data size `D` |
| `D` bytes from 19 | the **data** |
| 13 bytes from `19 + D` | the **XML block's** fixed part: `u32` test value `0x70`, `u32` length (not read), `u8` magic byte `0x2A`, `u32` `c`, the XML's characters |
| `2c` bytes after it | the **XML**, UTF-16LE |

The magic bytes and the test value MUST be these, and the XML MUST lie within the file. The bytes
after the XML are the **tail**. The memory block has no ID. Its data is the data of the file's
image, if it has one, whatever its XML's `MemoryBlockID` says, and the file has at most one image.

The XML is read as [§2.2](#22-the-xml-header) says, with [§2.3](#23-images) and
[§2.4](#24-dimensions-and-channels) for its image, but for two things. An image need not have a
`Memory` element. XML that starts with `<Data>`, as an older writer's does, is read as if it were
`<LMSDataContainerHeader Version="2"><Element>` followed by that XML and the end tags of those
elements, so its image's path is `[null]`, and it has no `Name` or `UniqueID`.

A LOF of no image is accepted. LAS X writes one beside a frame image, of a `SimpleListInMemory`:
its output is the root and `refkv_source/file`.

### 2.6 LIFEXT files

A **LIFEXT** file holds optional data that LAS X writes beside a LIF file: pyramid levels and
histograms of the LIF file's images. It is a LIF file ([§2.1](#21-blocks)) but for two things. The
root of its XML header is `LMSDataContainerEnhancedHeader`, its elements under children of the root
named `ChildrenOf`. And the data size of each of its memory blocks is a `u64`, also in the files of
`Version` 1 that LAS X writes. A `ChildrenOf` has an attribute `MemoryBlockID`, the ID of a memory
block in the LIF file, whose image the elements under it belong to.

The images of a LIFEXT file are read as a LIF file's are ([§2.3](#23-images)) and each is an image of
its output. The profile reads the LIFEXT file alone: it presents the images the file holds, records
the `MemoryBlockID` each belongs to as its `parent` ([§5.2](#52-the-images)), and does not look for
the LIF file, which the LIFEXT file does not name. Nor does a LIF file name its LIFEXT file, so
[§7.2](#72-reading) reads none for a LIF file (for the reason of
[zarrify §1.9](../../spec/zarrify.md#19-sources-beside-the-input), **Probing**): to present a file's LIFEXT
images, zarrify the LIFEXT file.

## 3. Placement

### 3.1 Data types

A channel's **item size** `e` and data type, by its `Resolution` and `DataType`:

| `Resolution` | item size `e` | data type, `DataType` 0 | data type, `DataType` 1 |
|---|---|---|---|
| 1–8 bits | 1 byte | `uint8` | rejected |
| 9–16 bits | 2 bytes | `uint16` | `float16` |
| 17–32 bits | 4 bytes | `uint32` | `float32` |
| 33–64 bits | 8 bytes | `uint64` | `float64` |

(So 12 bits are `uint16`, and a float of 8 bits is rejected.) Every channel of an image MUST
have one data type, the image's. Samples are little-endian.

### 3.2 Channels

An image's channels are taken in ascending order of their `BytesInc` (two channels of one
`BytesInc` reject the input): channel `c`, from 0, has the `c`-th, `o_c`. The image MUST have a
dimension of `DimID` 1: its **X** is the used one, else the first, of `BytesInc` `s_x`, and its
channels are:

| channels | when | samples |
|---|---|---|
| **planar** | `s_x = e` | each channel's samples are an image of their own, from `o_c` |
| **interleaved** | there are `n > 1` channels, `s_x = n × e` and `o_c = c × e` | a pixel holds one sample of each channel, in order (RGB data, as LAS X writes it) |
| (none) | otherwise | the input is rejected |

The sample of channel `c` at the index `i_d` along each dimension `d` is at `o_c + Σ i_d × s_d`
bytes into the data of the image's memory block, `s_d` the dimension's `BytesInc`. The image's
**extent** is `O + Σ (N_d − 1) × s_d + e` over its dimensions (`N_d` its `NumberOfElements`,
`O` the largest `o_c`), computed exactly, which MUST be at most its block's data size `D`.

### 3.3 Axes and fields

The image's axes ([§11](#11-arrays)) are `t` when its dimension of
`DimID` 4 is used, `c` when it has more than one channel, `z` when its dimension of `DimID` 3 is
used, then `y` and `x`. Its shape is `N_T`, the number of channels, `N_Z`, `N_Y` and `N_X` (each
for its axis present; `N_Y` is 1 when the image has no used dimension of `DimID` 2, as a line
scan over time, `x` and `t`, has none). Each number of the shape MUST be at most 2^31.

Its **field dimensions** are its used dimensions of any other `DimID`, in document order,
`d_1, …, d_q`, and its **fields** the combinations of their indexes: field `f = i_1 + N_1 × (i_2 +
N_2 × (…))` (the first fastest) has the **offset** `Σ i_j × s_j`; there are `F = N_1 × … × N_q`
of them, one when `q` is 0, at most 65536. The image's **planes** are `N_T × n' × N_Z × F`
(`n'` the number of channels, or 1 when they are interleaved: a band of each is a chunk), at
most the references a run makes, `2^22 + 4 ×` the file's size: a dimension whose `BytesInc`
is 0 repeats a plane without growing the extent. Both bounds are budgets, which a caller raises
([§7.3](#73-rejection)). Each field is an image of the output
([§4.2](#42-images)): OME-NGFF 0.5 has no axis for a mosaic's tile, a wavelength or a rotation.

### 3.4 Rows and bands

A row is `R = N_X × s_x` bytes. When Y is used, its `BytesInc` `s_y` MUST be at least `R`; the
rows are **packed** when it is `R`, or Y unused, and **padded** otherwise (stride-aligned RGB
rows), the bytes between them in no chunk.

A chunk holds a **band** of `b` rows of one plane. `b` is the largest divisor of `N_Y` such that
`b × R ≤ 2^24` and, for padded rows, a band of `b` rows (`b` ranges of `R` bytes, `s_y` apart)
starting at the farthest band's offset ([the profile §7.4](#74-chunk-references): the last band
of the plane of the last time, channel, depth and field) has a reference payload of at most
65519 bytes ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)); at least 1. So every chunk is one
range of its block, or for padded rows the ranges of its rows, and holds at most 16 MiB
(or one row).

## 4. Output

### 4.1 The hierarchy

The nodes, whose entries are listed in [Layout](#layout):

| node | when | what |
|---|---|---|
| `zarr.json` | always | the root group, declaring the convention ([§1](#1-declaration)). When the file has a series (below), its attributes have `"ome": {"version": "0.5", "bioformats2raw.layout": 3}` |
| `OME/zarr.json` | the file has a series | a group with `{"ome": {"version": "0.5", "series": ["0", "1", ...]}}`, one per series |
| `<s>/zarr.json` and its array `<s>/0` | for each series | series `s`, an image ([§4.2](#42-images), [§4.3](#43-image-arrays)) |
| `refkv_source/zarr.json` | a LAS X project's source metadata node has a member | `{"empty": E}`, present when a file read is empty ([§15](#15-the-sources-bytes)) |

The **series** are the fields of the images, numbered from 0: image 0's fields in order, then
image 1's, and so on. A file without images (only folders, or FLIM data) is accepted: its
output is the root and `refkv_source/file`.

### 4.2 Images

Series `s`, field `f` of image `k`, is an image ([§12](#12-images))
of one dataset, `"0"`, and no translation. Its source metadata is [§5.2](#52-the-images)'s, a
[`LifImage`](#type-lifimage). Its `name`, by whether the image's `Name` is present, not empty
and at most 256 bytes in UTF-8 (a **valid** `Name`), and by its field dimensions, `<f>` in
decimal:

| the image's `Name` | field dimensions | `name` |
|---|---|---|
| valid | none | the `Name` |
| valid | its only field dimension is of `DimID` 10 | the `Name` followed by ` (tile <f>)` |
| valid | some, other than a single one of `DimID` 10 | the `Name` followed by ` (field <f>)` |
| not valid | its only field dimension is of `DimID` 10 | `tile <f>` |
| not valid | some, other than a single one of `DimID` 10 | `field <f>` |
| not valid | none | no `name` |

**Scale.** `c` is 1. Along `x`, `y`, `z` and `t`, the dimension of its `DimID` (1, 2, 3, 4)
that is used gives the step `|L / (N − 1)|` (binary64: the division, then the magnitude), `L`
its `Length` (a decimal) and `N` its `NumberOfElements`; the scale is 1, without a unit, when
the dimension is unused, `Length` is not a decimal, or the step is not finite and positive.
Otherwise:

| axis | `Unit` | scale | unit |
|---|---|---|---|
| `x`, `y`, `z` | a length symbol of [§13](#13-units) | the step converted to micrometers, `step × (size(Unit) / 1e-6)` (`m`, as LAS X writes, gives `step × (1 / 1e-6)`), when finite and positive; else 1 | `micrometer`; none when the converted step is not finite and positive (scale 1) |
| `t` | a time symbol of [§13](#13-units) (`s`, `ms`, `min`, `h`) | the step | that unit |
| any | otherwise | the step | none |

Origins are not translations: each image keeps its own (its dimensions'), and a mosaic's tiles
their stage positions, in its source metadata ([§4.4](#44-mosaics)).

**omero.** When the image has at most 64 channels, `M` has `"omero": {"channels": [...]}`, one
[`OmeroChannel`](#type-omerochannel) per channel `c`:

| member | value |
|---|---|
| `label` | `C<c>` |
| `color` | by its `ChannelTag`, else by its `LUTName` (below) |
| `active` | `true` |
| `window` | for an unsigned type, `{"min": 0, "max": V, "start": 0, "end": V}`, `V = 2^b − 1`, `b` the channel's `Resolution` (4095 for 12-bit data in `uint16`); no window for a float |

The color is `FF0000`, `00FF00` or `0000FF` for a `ChannelTag` of 1, 2 or 3, else by its
`LUTName`, compared in ASCII lower case:

| `LUTName` | color |
|---|---|
| `red` | `FF0000` |
| `green` | `00FF00` |
| `blue` | `0000FF` |
| `cyan` | `00FFFF` |
| `magenta` | `FF00FF` |
| `yellow` | `FFFF00` |
| anything else | `FFFFFF` |

### 4.3 Image arrays

The array of series `s`, at `<s>/0` ([§11](#11-arrays)):

<a id="type-lifarray"></a>**`LifArray`**, the array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | the image's ([§3.3](#33-axes-and-fields)) |
| `data_type` | string | required | the image's ([§3.1](#31-data-types)) |
| `chunk_grid` | object | required | regular, its chunk shape 1 for `t` and `z`, the number of channels for `c` when they are interleaved and 1 when they are planar, the band `b` for `y` ([§3.4](#34-rows-and-bands)) and `N_X` for `x` |
| `fill_value` | number | required | 0 |
| `codecs` | array of object | required | `transpose` ([§11](#11-arrays)) when the channels are interleaved (a chunk holds `[y, x, c]`), then `bytes`, little-endian for an item of more than one byte |
| `dimension_names` | array of string | required | the image's axes ([§3.3](#33-axes-and-fields)) |
| `attributes` | object | required | `{}` |

**Chunks:** the chunk at `t`, `c`, `z` (each for its axis present), `j`, 0 holds band `j` (rows
`j × b` to `j × b + b − 1`) of the plane of that time, channel (all channels when they are
interleaved, at `c` = 0), depth and the series' field, a [`LifChunk`](#type-lifchunk), as
[the profile §7.4](#74-chunk-references) references it. Every chunk is present.

### 4.4 Mosaics

A tile scan is an image with a used dimension of `DimID` 10, one element per tile, whose
`Data/Image` has an `Attachment` named `TileScanInfo` with a child `Tile` per tile (its
`FieldX`, `FieldY` and stage position `PosX`, `PosY`, `PosZ`). Tiles overlap: the stage moves
less than a field of view between them, and LAS X stitches them into a merged image, which it
writes as an image of its own. Each tile is a series of the output, as a CZI tile is an array of
its own ([the CZI convention §4.4](../czi/spec.md#44-tiles)): its pixels as the file holds them, its
place in [§5.2](#52-the-images)'s `tile` and `tile_scan`, and nothing stitched. The tiles have no
translation: the stage frame's direction and origin (`FlipX`, `FlipY`, `SwapXY` and the
objective's) are not in the image's own frame, so a viewer places them from the source metadata,
or shows the merged image.

## 5. Source metadata

### 5.1 The root

<a id="type-lifroot"></a>**`LifRoot`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `version` | integer | required | `V`, the file's version ([§2.2](#22-the-xml-header)): 1 or 2 |
| `file` | string | optional | `"lof"` for a LOF ([§2.5](#25-leica-object-files)), `"lifext"` for a LIFEXT file ([§2.6](#26-lifext-files)), `"set"` for a LAS X project ([§8](#8-las-x-documents)), then `V` being its named document's; absent for a LIF file |
| `files` | array of string | optional | of a LAS X project: the key of every sibling, as found, in the order they were found |
| `not_presented` | array of [`LifNotPresented`](#type-lifnotpresented) | optional | of a LAS X project: the images [§8.4](#84-the-images) leaves out, in the walk's order; absent when there is none |

<a id="type-lifnotpresented"></a>**`LifNotPresented`**, an image a project's output leaves out:

| member | type | presence | value |
|---|---|---|---|
| `path` | array of (string or `null`) | required | its path ([§8.4](#84-the-images)) |
| `document` | string | required | the key of the document that describes it |
| `reason` | string | required | why, naming the entries of its `Memory` |

Everything else is on the images, or in the source's bytes, which the hierarchy references under
`refkv_source` ([§15](#15-the-sources-bytes)).

### 5.2 The images

The `S` of series `s`, field `f` of image `k`, has these members, in this order:

<a id="type-lifimage"></a>**`LifImage`**, an image group's `S`:

| member | type | presence | value |
|---|---|---|---|
| `image` | integer | required | `k` |
| `path` | array of (string or `null`) | required | the image's path ([§2.3](#23-images)), an array of strings and `null`s |
| `parent` | string | optional | in a LIFEXT file, the `MemoryBlockID` of the `ChildrenOf` that holds the image ([§2.6](#26-lifext-files)) |
| `attributes` | [`LifAttributes`](#type-lifattributes) | required | the image element's attributes (`Name`, `UniqueID`, ...) |
| `memory` | [`LifAttributes`](#type-lifattributes) | optional | its `Memory` element's attributes (`Size`, `MemoryBlockID`); only an image of a LOF may have none |
| `dimensions` | array of [`LifAttributes`](#type-lifattributes) | required | each dimension's attributes, in document order |
| `channels` | array of [`LifAttributes`](#type-lifattributes) | required | each channel's attributes, in document order (not the channel order of [§3.2](#32-channels)) |
| `tile_scan` | [`LifAttributes`](#type-lifattributes) | optional | when the image's only field dimension is of `DimID` 10 and its `TileScanInfo` attachment ([§4.4](#44-mosaics)) has a child `Tile`, the attachment's attributes |
| `field` | [`LifField`](#type-liffield) | optional | when the image has field dimensions |
| `tile` | [`LifAttributes`](#type-lifattributes) | optional | when `tile_scan` is present and the attachment has an `f`-th child `Tile` (from 0), that child's attributes |

<a id="type-lifattributes"></a>**`LifAttributes`**, an element's **attributes**: a JSON object of
its attributes' values as strings, references decoded, in document order (of a repeated name,
the first):

| member | type | presence | value |
|---|---|---|---|
| each attribute of the element, by its name | string | optional | the attribute's value, when the element has it |

<a id="type-liffield"></a>**`LifField`**: an object whose members are the image's field
dimensions' `DimID`s, as text, in the order of the field dimensions `d_1, …, d_q`
([§3.3](#33-axes-and-fields)), and the field's index along each:

| member | type | presence | value |
|---|---|---|---|
| each field dimension's `DimID`, in decimal | integer | required | the field's index along that dimension, from 0 |

The rest of the XML header (the experiment, the hardware settings, time stamps, LUTs and every
other attachment) is in the source's bytes, which the hierarchy references at `refkv_source/file`,
or, of a LAS X project, its objects' under `refkv_source/objects/` ([§15](#15-the-sources-bytes)).

## 6. Example

A tile scan at `https://example.org/g.lif` (`lif_mosaic_overlap.lif` of the fixtures): one
image, `mosaic`, of two planar `uint16` channels and four overlapping tiles of 8 × 6 pixels
(dimensions X, Y and the mosaic, `DimID` 10, with the channels between Y and the mosaic). The
root:

```json
{
  "zarr_format": 3,
  "node_type": "group",
  "attributes": {
    "ome": {"version": "0.5", "bioformats2raw.layout": 3},
    "zarr_conventions": ["(the CMO of §1)"],
    "refkv_zarrified": {"profile": "lif", "version": 0, "source": {"url": "https://example.org/g.lif", "size": 4523}, "lif": {"version": 2}}
  }
}
```

`OME/zarr.json` lists the series `"0"` to `"3"`, one per tile. Series `1`'s `ome` and source
metadata:

```json
{
  "version": "0.5",
  "multiscales": [{
    "name": "mosaic (tile 1)",
    "axes": [
      {"name": "c", "type": "channel"},
      {"name": "y", "type": "space", "unit": "micrometer"},
      {"name": "x", "type": "space", "unit": "micrometer"}
    ],
    "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [1, 2.2, 2.142857142857143]}]}]
  }],
  "omero": {"channels": [
    {"label": "C0", "color": "FFFFFF", "active": true, "window": {"min": 0, "max": 65535, "start": 0, "end": 65535}},
    {"label": "C1", "color": "FFFFFF", "active": true, "window": {"min": 0, "max": 65535, "start": 0, "end": 65535}}
  ]}
}
```

```json
{
  "image": 0,
  "path": ["g.lif", "mosaic"],
  "attributes": {"Name": "mosaic", "Visibility": "1", "CopyOption": "1", "UniqueID": "..."},
  "memory": {"Size": "768", "MemoryBlockID": "MemBlock_1"},
  "dimensions": [
    {"DimID": "1", "NumberOfElements": "8", "Origin": "0.000000e+000", "Length": "1.500000e-05", "Unit": "m", "BitInc": "0", "BytesInc": "2"},
    {"DimID": "2", "NumberOfElements": "6", "Origin": "0.000000e+000", "Length": "1.100000e-05", "Unit": "m", "BitInc": "0", "BytesInc": "16"},
    {"DimID": "10", "NumberOfElements": "4", "Origin": "0.000000e+000", "Length": "0.000000e+00", "Unit": "", "BitInc": "0", "BytesInc": "192"}
  ],
  "channels": ["(two ChannelDescriptions, BytesInc 0 and 96)"],
  "tile_scan": {"Name": "TileScanInfo", "Application": "LAS AF", "FlipX": "0", "FlipY": "0", "SwapXY": "0"},
  "field": {"10": 1},
  "tile": {"FieldX": "1", "FieldY": "0", "PosX": "0.000106500", "PosY": "0.000200000", "PosZ": "0"}
}
```

Its array `1/0` is `uint16` of shape `[2, 6, 8]` and chunk shape `[1, 6, 8]`; its chunk
`1/0/c/1/0/0` is the 96 bytes of channel 1 of tile 1, at 192 + 96 bytes into the block's data.

# Part 2. The profile

The LIF profile of [spec/zarrify.md](../../spec/zarrify.md) is [§7](#7-lif-profile) of this document.
(Conformance is spec/zarrify.md's [Appendix A](../../spec/zarrify.md#appendix-a-conformance).) What every
profile's Part 2 shares is in [spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 7. LIF profile

### 7.1 Detection

**Signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/lif/profile.json](../../formats/lif/profile.json)), either of two:

1. Bytes 0–3 of `H` are `70 00 00 00` (the test value) and byte 8 is `2A` (the magic byte). No other
   profile's signature matches these bytes: a NIfTI file starts with a header size of 348 or 540, the
   others with a magic number of their own. A LOF or a LIFEXT file starts with the same bytes, and its
   XML says which it is ([§2.2](#22-the-xml-header)).
2. `H` starts with the UTF-8 byte order mark `EF BB BF` or with `<?xml`, and holds the bytes
   `LMSDataContainerHeader`: a LAS X document, an input of [§8](#8-las-x-documents). No other signature
   tests for XML, so nothing else claims these bytes, and a LIF file's XML is UTF-16 at byte 13. LAS X
   writes the root within the first 100 bytes.

### 7.2 Reading

The zarrifier reads, in any order ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), evaluation
order):

1. the header block's fixed part, its first 13 bytes, which MUST lie within the file, and the
   XML header;
2. **the walk.** From `o = 13 + 2c`: if `o` is the file's size, the walk ends with an empty tail.
   Otherwise the `H` bytes at `o` are a memory block's fixed part when they lie within the file,
   their test value is `0x70` and both magic bytes `0x2A`, its ID ends within the file, its `D`
   is at most 2^53 − 1 and its data ends within the file; the walk then continues at the end of
   its data. When they are not, the walk ends and the tail is the bytes from `o` to the end of the
   file. The walk rejects only past the budget `lif.max_blocks` ([§7.3](#73-rejection)): a block
   that cannot be read ends it, and an image whose block lies after it names a block the file does
   not hold ([§7.3](#73-rejection)).

A LOF has no walk. After step 1 it is read in order: the 19 bytes of its version fields and memory
block's fixed part, and its XML block's fixed part and XML ([§2.5](#25-leica-object-files)). Its one
memory block counts towards the budget `lif.max_blocks`, as a walk's blocks do: below 1, it refuses
the input.

Nothing else is read: no byte of a block's data. (The implementations read the first 64 KiB,
then the rest of the XML header when it is longer, then the blocks' fixed parts and IDs in
batches at the offsets the XML's `Memory` elements predict: the first one's (the file's own
element's), then those with a `Size` above 0, each ID once, in document order, since LAS X
writes no block for its folders' empty and repeated IDs. A file whose blocks follow its elements
is walked in one round of requests, and each block the prediction misses costs another. The prediction decides only what is read ahead, never
the output. A LOF's XML is read, with its fixed part, in a read of at most 1 MiB from the end of the
data, then of the rest of the XML when it is longer.)

### 7.3 Rejection

The input is rejected when a read of [§7.2](#72-reading) step 1 lies outside the file, when a
rule of this profile fails, and wherever the convention says the input is rejected or that
something MUST hold: the header block ([§2.1](#21-blocks): test value, magic byte, the XML
within the file), the XML header ([§2.2](#22-the-xml-header): UTF-16, the root, the
version), a LOF's parts ([§2.5](#25-leica-object-files): their magic bytes and test value, the XML
within the file, at most one image), each image ([§2.3](#23-images): its `Memory`, its memory block found once and named by
it alone; [§2.4](#24-dimensions-and-channels): its dimensions and channels and their
attributes; [§3](#3-placement): its data type, channels, X, rows, extent, shape and planes), the images in
document order. The walk ([§7.2](#72-reading) step 2) rejects only past its budget, and what only
the source metadata reads never does.

**Limits.** These bound memory, time and the documents; exceeding one rejects the input. Each but
the array extent is a budget, by the name below, which a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): an input past one is a budget error
naming it, its message the check's with the prefix `budget: ` and the suffix ` (limit "<name>")`
(`budget: image <k> (<name>) has <F> fields, more than 65536 (limit "lif.max_series")`); a message
states the limit in force, the caller's or else the value below, in decimal (`budget: the XML header
of <c> characters is longer than 134217728 bytes (limit "lif.max_xml")`). The array
extent, as CZI's ([formats/czi/spec.md §7.3](../czi/spec.md#73-rejection)), is no budget: an input
past it is rejected.

| limit | value | bounds | budget |
|---|---|---|---|
| the XML header, a LOF's XML | 2^27 bytes | the parse, which reads it whole | `lif.max_xml` |
| dimensions of an image | 16 | an image's documents | `lif.max_dimensions` |
| channels of an image | 1024 | an image's documents (`omero` lists at most 64) | `lif.max_channels` |
| array extent | each number of an image's shape at most 2^31 | shapes | none |
| fields of an image, and series | 65536 | the `OME` series list, as for CZI and ND2 | `lif.max_series` |
| planes of an image | `2^22 + 4 ×` the file's size | its chunks, before they are listed | `references`, refkv's own |
| memory blocks the walk reads | 2^20 | the walk, which holds each block's fixed part and ID: the block after them refuses the input | `lif.max_blocks` |
| entries of the IR's chunk map | what remains of `rows` ([spec/stored-array.md §6](../../spec/stored-array.md#6-in-the-ir)) | the images' stored arrays, before their rows are made | `rows`, refkv's own |

Every document is then bounded: the root's by its one member, and each image's by its element's
attributes, at most 16 dimensions and 1024 channels.

### 7.4 Chunk references

All references are ranges of source 0; this profile has no data sources. Let `B` be the offset
of the data of the image's memory block (its start plus `H + 2m`; in a LOF, 62). Series `s`, field `f` of an
image, has, for each plane of time `t`, channel `c` (only `c` = 0 when interleaved) and depth
`z` (each from 0; 0 for an axis the image lacks), the plane offset

`P = B + o + t × s_T + z × s_Z + (the offset of field f)`

where `o` is `o_c`, or 0 when the channels are interleaved, and `s_T`, `s_Z` the `BytesInc` of
the T and Z dimensions ([§3.3](#33-axes-and-fields)). Band `j` of the plane is the chunk of
[§4.3](#43-image-arrays), by its rows ([§3.4](#34-rows-and-bands)). Pixels are never copied.

<a id="type-lifchunk"></a>**`LifChunk`**, band `j` of the plane at `P`:

| part | range | presence | value |
|---|---|---|---|
| the band, packed rows | source range `(0, P + j × b × R, b × R)` | optional | for packed rows: the single range |
| row `r` of the band, padded rows | source range `(0, P + (j × b + r) × s_y, R)` | optional | for padded rows: `b` ranges, `r` = 0 to `b − 1`, in order |

### 7.5 What the profile does not read

| input | what it is | outcome |
|---|---|---|
| a **LIFEXT** file beside a LIF file | not named by the LIF file | not read ([§2.6](#26-lifext-files)): it is an input of its own |
| an image in **`Frame`s** of a LAS X project | TIFF, JPEG, PNG or BMP files, of one image or of a plane each | not presented, and recorded ([§8.4](#84-the-images)): its files are not read |
| **FLIM** raw data | `SingleMoleculeDetection` elements, photon arrival histograms | has no image: its blocks are in the file's bytes only |

LIF stores pixels uncompressed and unpacked, so every image the convention gives a layout is
referenced, not decoded.

### 7.6 Decisions

- **Hierarchy.** A file holds a tree of elements (folders and images), each image with its own
  memory block. The output is a bioformats2raw collection of the images in document order, as
  the CZI and ND2 profiles collect their scenes and positions, with each image's path in the
  tree on its group ([§5.2](#52-the-images)). A field dimension (a mosaic's tiles, a lambda
  scan's wavelengths) selects an image, as ND2's positions and CZI's scene, illumination and
  view dimensions do: OME-NGFF 0.5 has room for one time axis, one channel axis and space.
- **Axes and chunks.** The axes come from `DimID`, not from the order of the dimensions: LAS X
  usually stores channels between Y and Z (or outside T), and the `BytesInc` of each dimension
  and channel places every plane, so a chunk is a band of one plane whatever the order of the
  others. Bands follow the CZI profile's row bands, bounded at 2^24 bytes.
- **Channels.** Planar channels are chunks of their own; interleaved channels (RGB) are one
  chunk with `c` inside it and the `transpose` codec, as the TIFF profile reads interleaved
  samples. The channel order is the bytes' order (`BytesInc`): BGR data stays BGR, labeled by
  `ChannelTag`'s colors, as the CZI convention keeps its subblocks' B, G, R order.
- **Mosaics.** Not stitched; each tile is an image with its stage position in its source
  metadata ([§4.4](#44-mosaics)), as CZI keeps each overlapping tile.
- **Metadata.** Nothing is lost: the XML header and every block are in the file's bytes, which the
  hierarchy references whole, and each image's element, memory, dimensions and channels are on its group as text, as
  the XML writes them, so that no number changes in a translation.
- **LIFEXT files of several parents.** A LIFEXT file has a `ChildrenOf` for each image of the LIF
  file it adds to, as public files do, and each gives images here. liffile reads only the first.
- **LOF and LIFEXT.** A LOF is an image of one block and a LIFEXT file a LIF file's images in
  another root, so each has the layout a LIF file's images have: the same series, array and source
  metadata. A LIFEXT file is not joined to its LIF file: neither names the other. So it has its own
  output, with each image's `parent`, and a LIF file's output does not depend on a file beside it.
- **Signature.** Precedence 55, after CZI's: the test value and magic byte are five fixed bytes
  that no other signature reads.
- **Data types.** Every bit depth the XML can describe in whole bytes: 1 to 64 bits, as
  `uint8` to `uint64`, and `float16` to `float64`; the `Resolution` is kept as the window's
  range. Bit-packed data (`BitInc` other than 0), other data types, channels of two types, and
  channels that are neither planar nor interleaved cannot be referenced as chunks, and are
  rejected.
- **LAS X documents.** A project's documents describe the images a LIF file's XML header describes, so its
  output has the layout of a LIF file's, and its images their paths in the same tree. The documents are read
  whole, and referenced whole under `refkv_source/objects/`. A LOF gives what its document does, and LAS X writes both the same; the
  profile reads a LOF's for the layout, so that a project and a LOF of it give one image. [§8.2](#82-the-siblings)
  lists the rest.

## 8. LAS X documents

LAS X can save a project as many files instead of one LIF file: **documents**, which are XML, name one
another and name the files that hold the images. An XLEF is the experiment, an XLCF a collection, an
XLIF an image or another element, and an XLLF a folder view. Images are held in LOFs
([§2.5](#25-leica-object-files)), or in TIFF, JPEG, PNG or BMP files, one per plane or per image.

Such an input is a file read as a store ([zarrify §1.8](../../spec/zarrify.md#18-files-read-as-stores)), and its
output has the layout of [§4](#4-output): a bioformats2raw collection of the images, each with its path
in the tree of elements.

### 8.1 The documents

A document is UTF-8, usually after a byte order mark, and is read by the tag scan of
[§2.2](#22-the-xml-header). Its bytes MUST be valid UTF-8, its root MUST be named
`LMSDataContainerHeader`, with a `Version` of 1 or 2, and the root MUST have a child `Element`: the
document's **element**. So a document holds one element, and:

| path under the element | what |
|---|---|
| `Data/Experiment`, `Data/Collection`, ... | what it is; only `Data/Image` matters here: such an element is an **image** |
| `Data/Image` | as in [§2.3](#23-images) and [§2.4](#24-dimensions-and-channels) |
| `Memory` | its attribute `Size`, and the children that have an attribute `File`, its **entries**: `Block` (`Offset`, `Size`, `UUID`) or `Frame`, ... |
| `Children/Reference` | each with an attribute `File`, a **reference**, names a document, and may have a `UUID` |

A `Reference` without a `File` names nothing. Elements that are not images (`Data/Experiment`,
`Data/Collection`, LAS X's `Data/ProcessingControl` in `IOManagerConfiguation.xlif`, whose `Memory` has
a `Size` of 0, and a `Data/SimpleListInMemory`) add only the documents and LOFs they name.

A `Memory` of exactly one entry, a `Block` whose `File` ends in `.lof` in ASCII lower case, names a
**LOF**. It MUST have an integer `Offset` and an integer `Size` ([§2.2](#22-the-xml-header)), for an
element that is an image or not. Any other entries name nothing the profile reads ([§8.4](#84-the-images)).

### 8.2 The siblings

The sibling table ([zarrify §1.9](../../spec/zarrify.md#19-sources-beside-the-input)):

| what | it says |
|---|---|
| form | always: an input whose bytes match the second signature of [§7.1](#71-detection) is a file read as a store. A LIF, LOF or LIFEXT file names no sibling and is a file input |
| names | written: each `File` of a `Reference` or of a LOF's `Block`, percent-decoded once, each `\` a `/`, with `..` allowed, relative to the directory of the document that holds it, through the steps of **Naming**; **Case** applies. A name those steps reject rejects the input. `Frame`s and other entries are not made keys |
| probes | the keys that the documents of one level name, in one batch: a level's documents in the order read, each one's `Reference`s, then its `Block`. All required; an absent one rejects the input: ``the document "<key>" does not exist``, or ``the LOF "<key>"``, with the advice of **Absent names** below. Files a `Frame` names are not probed. A key already known is not probed again, and what it would have named is already known too, so a document that names itself or an earlier document adds nothing |
| identity | a `Reference`'s `UUID` against the `UniqueID` of the element of the document it names, and the `UniqueID` of an element that names a LOF against the `UniqueID` of the LOF's `Element`, where both exist; else ``the document "<key>" is not part of this experiment``, or ``the LOF "<key>"`` |
| order | first use |
| reads | a document is read whole. A LOF is read as [§7.2](#72-reading) says. Each is referenced whole at `refkv_source/objects/<k>` ([§15](#15-the-sources-bytes)). Nothing is read of what no document names |

**Case.** LAS X writes names in lower case on a file system that ignores it, so a written key differs
from the file's: `.%5Cmetadata%5Cseries010_edf001.xlcf` for `Metadata/Series010_EDF001.xlcf`. So this
profile says **Case** applies. A host that can list a local directory finds each key by listing it
segment by segment, and a key's object is the file's key as listed. Two entries that match only ignoring
case reject the input: ``the file "<key>" matches both "<a>" and "<b>"``. This listing happens whether or
not the written key opens, so that a file system that ignores case gives the same output as one that
does not.

**Absent names.** A web server cannot list a directory, so over HTTP, and in the browser, a written name
is the only key tried, and a set whose names are in another case than its files is rejected, unless the
server itself ignores case. The message says what to do: download the set, and zarrify the local copy
with `--url` naming where it is served. This reads the same output, with the keys the files have.
S3 stores are not listed for this today.

### 8.3 Limits

| limit | value | bounds |
|---|---|---|
| a document | 2^27 bytes, the budget `lif.max_document` | its parse |
| the documents of an input | 2^28 bytes in total, the budget `lif.max_documents` | the same |
| names | at most 65536 keys probed ([zarrify §1.9](../../spec/zarrify.md#19-sources-beside-the-input), **Bounds**) | requests |
| depth | 16 levels of documents, the named file being level 1, the budget `lif.max_depth`: ``budget: documents name documents more than 16 levels deep (limit "lif.max_depth")``. A level is the fewest references from the named file; the walk of [§8.4](#84-the-images) also holds to it | requests, and an image's `path` |
| a LOF | named by at most one document: two images must not name one block | as [§2.3](#23-images) |

The document, documents and depth limits are budgets, which a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)), as [§7.3](#73-rejection)'s are.

A document's or LOF's limits are the store run's besides: its reads ([zarrify §1.9](../../spec/zarrify.md#19-sources-beside-the-input), **Bounds**).

### 8.4 The images

The documents are walked from the named file, a document before the ones it names, and these in the
order of its `Reference`s, each document once. The walk gives the images in order, so that `k` and the
series ([§4.1](#41-the-hierarchy)) number the input's images as a LIF file's do, and each image's `path`
([§2.3](#23-images)) is the `Name` of each document's element on the way to it.

An image element with a LOF is **presented**. Its LOF MUST be a LOF ([§2.5](#25-leica-object-files),
`the LOF "<key>" is not a LOF file`), MUST have an image (``the LOF "<key>" that "<document>" names holds
no image``), and that image is the one the output has: its dimensions and channels are its LOF's, which
LAS X writes the same as its document's, and its checks are [§7.3](#73-rejection)'s, whose message then
starts with ``the LOF "<key>": ``. Its `Offset` plus its `Size` MUST be at most the LOF's data size `D`, and
the image's extent ([§3.2](#32-channels)) at most its `Size`: its plane offset ([§7.4](#74-chunk-references))
counts from `B` plus its `Offset`. LAS X writes an `Offset` of 0 and a `Size` of `D`.

Any other image element is **not presented**, and is recorded on the root
([§5.1](#51-the-root)) with its reason. That is an image in TIFF, JPEG, PNG or BMP `Frame`s, an image of
several `Block`s, an image whose `Block` is not of a LOF, and one whose `Memory` names no file. Its
document is still referenced whole under `refkv_source/objects/`, as is every other object read, so
nothing about it is lost but the reference to its pixels. A later version MAY present an uncompressed TIFF frame: a frame's `Size` is the
plane's, and its `Offset` where the plane falls in the image, so it needs each TIFF's strips read, and one
file for each plane at worst.

The references of an image are ranges of its LOF's object, named by object URL
([zarrify §1.8](../../spec/zarrify.md#18-files-read-as-stores)).

## 9. The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser of a LIF, LOF or LIFEXT file returns a **description** of the file: what it found of
the file's known structures, in Leica's own terms, for a projection to read with the IR and its
stored arrays ([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). Its JSON Schema is
[lif/description.json](description.json). It holds none of an output's decisions: the data type
([§3.1](#31-data-types)), the channels' order and colors ([§3.2](#32-channels), [§4.3](#43-image-arrays)),
the axes and fields ([§3.3](#33-axes-and-fields)), the bands ([§3.4](#34-rows-and-bands)), the scales
and units ([§4.3](#43-image-arrays)), the mosaic's tiles ([§4.4](#44-mosaics)), the series, the
root's source metadata ([§5](#5-source-metadata)), and which images of a LAS X project are presented
([§8.4](#84-the-images)) are refkv's **plan**, which the projection makes from the description alone,
with each image's checks ([§7.3](#73-rejection)). A LAS X project's store run returns a description
of its documents and LOFs, [below](#the-description-of-a-las-x-project).

A file's description is a JSON object with these members:

| member | value |
|---|---|
| `file` | `lif`, `lof` ([§2.5](#25-leica-object-files)) or `lifext` ([§2.6](#26-lifext-files)) |
| `size` | the file's size in bytes |
| `xml_characters` | the header block's XML length in characters ([§2.1](#21-blocks)) |
| `root` | the name of the XML's root element ([§2.2](#22-the-xml-header)), of a LOF its XML block's: `Data` of an older writer's LOF ([§2.5](#25-leica-object-files)) |
| `version` | the root's `Version`, 1 or 2; null of an older writer's LOF, whose root has none |
| `unique_id` | the `UniqueID` of the root's first `Element`; null without one |
| `object` | of a LOF ([§2.5](#25-leica-object-files)): `versions`, its two version fields; `xml_at`, the offset of its XML block; `xml_characters`, that block's XML length in characters; and `older`, whether the XML is an older writer's, whose root is `Data`. Null for a LIF or LIFEXT file |
| `blocks` | the memory blocks the walk found ([§7.2](#72-reading)), in the file's order, each an object below |
| `tail` | the bytes after the last block (of a LOF, after its XML block): `offset` and `length`; null when there are none |
| `images` | each image element of the XML ([§2.3](#23-images)), in document order, each an object below |

A memory block is an object: `offset`, where it starts; `id`, its ID's text (null when it is not
well-formed UTF-16, and for a LOF's one block, which has no ID field); `size`, `D`, its data's size;
and `data`, the offset of its data. Its IR struct is `blocks/<i>`, `i` its index in `blocks`
([formats/lif/source-model.md](source-model.md#elements)).

An image is an object:

| member | value |
|---|---|
| `name` | the element's `Name`; null without one |
| `path` | its path ([§2.3](#23-images)) |
| `parent` | of a LIFEXT file, the `MemoryBlockID` of the `ChildrenOf` that holds it ([§2.6](#26-lifext-files)); else null |
| `attributes`, `memory` | the element's attributes and its `Memory`'s ([§5.2](#52-the-images)); `memory` null without one |
| `dimensions`, `channels` | each `DimensionDescription`'s and each `ChannelDescription`'s attributes ([§2.4](#24-dimensions-and-channels)), in document order, as the XML writes them |
| `tile_scan` | its first `Attachment` named `TileScanInfo` ([§4.4](#44-mosaics)): `attributes`, the attachment's, and `tiles`, each child `Tile`'s; null without one |
| `block` | the first memory block of the ID its `MemoryBlockID` names (of a LOF, the file's one block), an index into `blocks`; null when the file holds none |
| `declared_by` | the key of its stored array ([spec/stored-array.md §2.1](../../spec/stored-array.md#21-keys)): the IR element of the XML that declares it, and its index among the arrays that XML declares, which is the image's index where every image has one; null of an image that has none (below), which the plan rejects |

Attribute values are text, with references decoded; of a repeated name, the first.

<a id="the-description-of-a-las-x-project"></a>**The description of a LAS X project** is a JSON
object with these members:

| member | value |
|---|---|
| `version` | the named document's `Version` ([§8.1](#81-the-documents)) |
| `named_key` | the named document's key |
| `files` | the key of every sibling, as found, in the order they were found ([§8.2](#82-the-siblings)) |
| `documents` | each document, in the order read, the named one first: `key`; `name`, its element's `Name` (null without one); `attributes` and `memory`, its element's and its `Memory`'s attributes (`memory` null without one); `image`, whether the element is an image; `entries`, each entry of its `Memory` with its `tag`, `file`, `offset` and `size` as written (null without one); `references`, each `Reference` with a `File`, as the `key` of the document it names, its `uuid` (null without one) and `document`, that document's index in `documents`; and `lof`, the LOF it names, an index into `lofs`, or null |
| `lofs` | each LOF a document names, in the order read: `key`, `size`, `object` (its object's IR element), `document` (the index of the document that names it) and `description`, the LOF's own description as a file's, above, whose `declared_by` names elements of the store IR |
| `ignored` | of a project read from a listed store, the keys the listing ignored ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)), in ascending order of their UTF-8 bytes; absent when there are none |

The parser checks what the documents and LOFs are ([§8.1](#81-the-documents), [§8.2](#82-the-siblings));
the walk of [§8.4](#84-the-images), each LOF's image's checks and its `Block`'s against the LOF are the
plan's.

What the parser still decides:

- The IR's data of a memory block is the first image's that names it, and that image's stored
  array is made where it has at least one dimension and one channel, and their `NumberOfElements`
  (at least 1), `BytesInc` and `Resolution` (1 to 64) are integers. Any other image has none, and
  the plan rejects it: one whose attributes are not so, one that names no memory block of the file,
  and one that shares its block with an earlier image.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 10. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's LIF profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in this
convention, each image group ([§1](#1-declaration)), and `refkv_source` of a LAS X project when it
has source metadata ([§15](#15-the-sources-bytes)). A node that declares it has, in its attributes,
the members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the CMO of [§1](#1-declaration) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on any other node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "lif", "version": N, "source": {"url": "<U>"}, "lif": S}
```

and on any other node `{"lif": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§5](#5-source-metadata) specifies: what the source's
header or metadata holds for that node, translated by [§14](#14-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"lif"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"lif"` | object | optional | `S`, the root's source metadata, a [`LifRoot`](#type-lifroot); present only when `S` has at least one member |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"lif"` | object | required | `S`, the node's source metadata, which has at least one member |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the source: of the file for a LIF, LOF or LIFEXT file, and of the named document for a LAS X project, its object URL ([§8](#8-las-x-documents)) |
| `size` | integer | optional | `Z`, the file's size in bytes, after `url`: present for a file input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and for no LAS X project, a file read as a store ([§15](#15-the-sources-bytes)) |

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
source metadata (a LAS X project's `empty` keys, [§15](#15-the-sources-bytes)). The references to
the source's bytes are under it too, as keys that are not nodes ([§15](#15-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§12](#12-images)) | the images, the collection's root and its `OME` group |
| `zarr_conventions` | [`Declaration`](#type-declaration) | nodes that declare the convention |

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

with no other members. Chunk keys are `<array path>/c/<i0>/<i1>/...`. A chunk whose data the file
does not contain has no entry (it reads as the fill value); in this convention every chunk is
present ([§4.3](#43-image-arrays)).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, which [§3.1](#31-data-types) gives |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number | required | `0` |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json` (an image's is an
[`ImageGroup`](#type-imagegroup), [§12](#12-images)):

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `{}`, or the members this convention gives: a [`CollectionRoot`](#type-collectionroot) on the root, a [`SeriesGroup`](#type-seriesgroup) on `OME`, a [`Declaration`](#type-declaration) on `refkv_source` when it declares the convention ([§10](#10-attributes)) |

This document names its arrays' type, [`LifArray`](#type-lifarray), after this one, by the members
it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape, `fill_value`, `codecs`,
`dimension_names` and `attributes`); the members it does not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that order: `t` (time), `c`
(channel), `z`, `y`, `x` (space). `y` and `x` are always present; [§3.3](#33-axes-and-fields) says
when the others are.

**Codecs.** `codecs` is built from these, in the order of their step: at most one codec of each
step, and always one of step 3.

| step | codec | when |
|---|---|---|
| 1 | `{"name": "transpose", "configuration": {"order": [...]}}` | a chunk's bytes hold the channel axis last ("interleaved"). `order` lists the array's axis indices in stored order: every axis except `c` in array order, then `c` |
| 3 | `{"name": "bytes"}` (no `configuration`) | a 1-byte data type |
| 3 | `{"name": "bytes", "configuration": {"endian": "little"}}` | a larger data type |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name, zarr-python's own:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `transpose` | zarr-python | zarr-python |  |

## 12. Images

An image is a group whose `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M}}`, where `M` is the OME-NGFF 0.5
object below. The image's other attributes are those of [§10](#10-attributes) (the convention's
declaration and property), and no other member is allowed. `M` is:

```json
{
  "version": "0.5",
  "multiscales": [{
    "name": "...",
    "axes": [{"name": "t", "type": "time", "unit": "second"}, ...],
    "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [...]}]}]
  }]
}
```

Its types, from the group's document down:

<a id="type-imagegroup"></a>**`ImageGroup`**, an image's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `ome`, an [`OmeImage`](#type-omeimage), and the members of a [`Declaration`](#type-declaration): every image group declares the convention ([§1](#1-declaration)) |

<a id="type-omeimage"></a>**`OmeImage`**, `M`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`Multiscale`](#type-multiscale) | required | one multiscale |
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`, only where [§4.2](#42-images) says so (**omero**) |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | optional | present only when [§4.2](#42-images) gives one |
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's array, in its order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | one level, the array `"0"` |

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"t"`, `"c"`, `"z"`, `"y"` or `"x"` (**Axes**, [§11](#11-arrays)) |
| `type` | string | required | `"time"` for `t`, `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | an OME-NGFF unit ([§13](#13-units)), only when [§4.2](#42-images) gives one (**Scale**) |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"` |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale) alone: this convention gives no translation ([§4.2](#42-images)) |

<a id="type-scale"></a>**`Scale`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"scale"` |
| `scale` | array of number | required | one number per axis |

<a id="type-omero"></a>**`Omero`**:

| member | type | presence | value |
|---|---|---|---|
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per channel, as [§4.2](#42-images) gives them |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present when the convention gives the channel a window: for an unsigned type ([§4.2](#42-images)) |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

**A collection.** The convention lays out the source's images as a **bioformats2raw collection**
(the OME-NGFF 0.5 `bioformats2raw.layout`), whose <a id="table-collection"></a>entries are:

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`CollectionRoot`](#type-collectionroot) | the root, which declares the convention ([§10](#10-attributes)) |
| `OME/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`SeriesGroup`](#type-seriesgroup) | the list of the images |
| `<k>/zarr.json` | group | [`ImageGroup`](#type-imagegroup) | image `k`, numbered from 0: here a series ([§4.1](#41-the-hierarchy)) |

`<k>` is an image's index in decimal. Where the convention lays out no image (a source that has
none, [§4.1](#41-the-hierarchy)), the root has no `ome` member and there is no `OME` group.

<a id="type-collectionroot"></a>**`CollectionRoot`**, the root's attributes:

| member | type | presence | value |
|---|---|---|---|
| `ome` | object | optional | `{"version": "0.5", "bioformats2raw.layout": 3}`, present when the collection has an image |
| `zarr_conventions`, `refkv_zarrified` | | required | a [`Declaration`](#type-declaration) |

<a id="type-seriesgroup"></a>**`SeriesGroup`**, `OME/zarr.json`'s attributes; it declares no convention:

| member | type | presence | value |
|---|---|---|---|
| `ome` | object | required | `{"version": "0.5", "series": [...]}`, `series` the images' paths, `"0"`, `"1"`, ..., in order |

## 13. Units

Unit symbols map to OME-NGFF units:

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

Any other symbol gives no unit (the scale is still used).

A **length** in one of these units converts to another by the units' sizes in meters: micrometer
1e-6, nanometer 1e-9, millimeter 1e-3, centimeter 1e-2, meter 1, angstrom 1e-10, picometer 1e-12,
inch 0.0254, foot 0.3048. A value `v` in unit `a` is `v × (size(a) / size(b))` in unit `b` (the
division first).

## 14. Source metadata as JSON

[§5](#5-source-metadata) lists, for each node, the source's fields and how each becomes a member of
`S`. Unless it says otherwise:

- **Names.** A field's member is named as the format's own specification names the field, and
  members appear in the order the section lists them. A field the source does not have is absent
  (not `null`). The order of an object's members is not significant: producers compare JSON values
  ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)), and a JavaScript producer
  cannot keep integer-like names in place.
- **Values** become JSON by their kind: an integer a JSON integer (an optional `-` and decimal
  digits, without a fraction or an exponent) of its exact value, and an array of values an array,
  in order.
- **Names from the source.** When two names of one object read alike, the first, in the order the
  convention gives, is kept and the others are left out (their values are not read).

Producers compare these as JSON values: numbers by their values (an integer exactly, every digit),
strings by their characters ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).

## 15. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by the format's own
specification. Which entries hold them depends on the input
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§1.8](../../spec/zarrify.md#18-files-read-as-stores)):

- **A file** (a LIF, LOF or LIFEXT file). The entry `refkv_source/file` is a reference whose single
  range is `(0, 0, Z)`, the whole file, `Z` its size, and the root's [`Source`](#type-source) has
  the member `size`, `Z`. There is no such entry when `Z` is 0.
- **A file read as a store** (a LAS X project, [§8](#8-las-x-documents)), whose objects are then the
  files it found, the named document and the documents and LOFs the profile probed for, read or not.
  Every object whose size `s` is not 0, and that no other entry of the hierarchy references whole
  (by a range of that object from 0, of `s` bytes), is the entry `refkv_source/objects/<k>`, `k` its
  key escaped (below), a reference whose single range is the whole object. The keys of the objects
  of size 0 are the member `empty` of `refkv_source`'s source metadata ([§10](#10-attributes)), in
  ascending order of their UTF-8 bytes, present only when it is not empty. So every object is
  referenced whole, in one range, by an entry, or named in `empty`.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node ([§10](#10-attributes)), present when it has source metadata: its `empty` member, when present |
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
a file re-published under one name. The source table pins each of these references' sources
([spec/refkv.md §5.1](../../spec/refkv.md#51-pins)): a file input's with its size, and its strong ETag when
every response gave the same one ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)); a file read as a
store's objects with their sizes alone ([spec/zarrify.md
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
