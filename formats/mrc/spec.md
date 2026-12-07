# MRC

The Zarr layout of an MRC2014 file (`.mrc`, `.mrcs`, `.map`, `.rec`, `.st`), gzipped or not
(`.map.gz`, `.mrc.gz`), and the translation of its header into JSON. The rules it shares with refkv's other conventions are stated for it in
[Part 3](#part-3-the-conventions-general-rules).
How refkv produces this layout as a reference store, and which files it
accepts, is the MRC profile, [Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `2aacd010-2ed1-4748-bc3c-5dd5e840bbce` ·
Schema: [schema.json](schema.json)

Changes: [changes/mrc/](changes/), one file per change.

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
   hierarchy references the source's bytes, whole ([§15](#15-the-sources-bytes)), so what the layout does not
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
| `zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | `M`: one level, the array `0`, with the scales and translation of [§4.2](#42-scales-units-and-position), and `omero` as [§4.3](#43-channels) says |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"mrc"`, `version` the convention's version, `source.url` the file's URL, `source.size` its size, and `layouts` `{"dataset": "dataset"}` unless the dataset layout is left out ([§1](#1-declaration)) |
| `zarr.json#/attributes/refkv_zarrified/mrc` | attribute | [`MrcRoot`](#type-mrcroot) | the root's source metadata ([§5.1](#51-the-root)) |
| `0/zarr.json` | array | [`MrcArray`](#type-mrcarray) | the values ([§4.1](#41-the-array)) |
| `0/c/<coords>` | chunk | [`MrcChunk`](#type-mrcchunk) or [`MrcGzipChunk`](#type-mrcgzipchunk) | every chunk of the array ([§8.2](#82-chunks)), or the one chunk of a gzipped file ([§8.4](#84-gzipped-files)) |
| `dataset/**` | subtree | [the dataset's entries](../mrc-dataset/spec.md#layout) | the dataset layout ([§1](#1-declaration), [mrc-dataset.md](../mrc-dataset/spec.md)), unless a zarrifier leaves it out |
| `refkv_source/file` | object | the reference `(0, 0, Z)`, `Z` the file's size | [the source's entries](#table-source): the file's bytes, whole ([§5](#5-source-metadata)) |

| placeholder | value |
|---|---|
| `<coords>` | the chunk's coordinates along the array's axes, in decimal, one key segment each, in the axes' order ([§4.1](#41-the-array)): two segments for an image, three for an image stack or a volume, four for a volume stack |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source
metadata of [§5.1](#51-the-root) as the member `"mrc"`. Its CMO is:

```json
{
  "uuid": "2aacd010-2ed1-4748-bc3c-5dd5e840bbce",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/mrc/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/mrc/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a MRC source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"2aacd010-2ed1-4748-bc3c-5dd5e840bbce"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/mrc/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-mrc-v<N>/formats/mrc/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/mrc/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-mrc-v<N>/formats/mrc/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a MRC source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

There are no other members. The convention's version is in the URLs, and changes as
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**, says.

The array has no attributes.

The hierarchy also holds the file as a **dataset**: the group `dataset`,
which declares the MRC dataset convention
([mrc-dataset.md](../mrc-dataset/spec.md), [§16](#16-dataset-layouts))
and which xarray opens with named dimensions and coordinates in angstroms.
The root's property names it: `"layouts": {"dataset": "dataset"}`, after
`source`. A zarrifier told to write the image layout alone
([spec/zarrify.md §1.7](../../spec/zarrify.md#17-named-inputs-and-layouts)) writes no group `dataset`, and
the root's property has no `layouts`.

## 2. The header

The file's **header** is its first 1024 bytes, in the file's byte order
([§8.1](#81-header)). Its fields, in the order of the file, are those of
the MRC2014 standard (Cheng et al., 2015, and the CCP4 map format), at these
byte offsets. Their types:

| type | value |
|---|---|
| `i32` | a two's complement integer |
| `f32` | an IEEE 754 binary32 number (converted to binary64 exactly) |
| `u8` | an unsigned byte |
| `char[k]` | `k` bytes of text |
| `bytes[k]` | `k` opaque bytes |
| `T[k]` | `k` consecutive values of type `T`, indexed from 0 |

| field | offset | type | meaning |
|---|---|---|---|
| `nx` | 0 | `i32` | columns (the fastest dimension) |
| `ny` | 4 | `i32` | rows |
| `nz` | 8 | `i32` | sections (the slowest dimension) |
| `mode` | 12 | `i32` | the data type ([§3](#3-data-types)) |
| `nxstart` | 16 | `i32` | the first column's index in the unit cell |
| `nystart` | 20 | `i32` | |
| `nzstart` | 24 | `i32` | |
| `mx` | 28 | `i32` | the grid's sampling along x |
| `my` | 32 | `i32` | along y |
| `mz` | 36 | `i32` | along z (a volume stack: the sections per volume) |
| `cella` | 40 | `f32[3]` | the cell's dimensions along x, y and z, in angstroms |
| `cellb` | 52 | `f32[3]` | the cell's angles, in degrees |
| `mapc` | 64 | `i32` | the axis the columns run along: 1 x, 2 y, 3 z |
| `mapr` | 68 | `i32` | the rows' |
| `maps` | 72 | `i32` | the sections' |
| `dmin` | 76 | `f32` | the least value |
| `dmax` | 80 | `f32` | the greatest value |
| `dmean` | 84 | `f32` | the mean value |
| `ispg` | 88 | `i32` | the space group: 0 an image or a stack of images, 1 to 230 a volume, 401 and up a stack of volumes |
| `nsymbt` | 92 | `i32` | the extended header's length in bytes |
| `extra1` | 96 | `bytes[8]` | extra space (IMOD and others write their own fields here) |
| `exttyp` | 104 | `char[4]` | the extended header's type: `CCP4`, `MRCO`, `SERI`, `AGAR`, `FEI1`, `FEI2`, `HDF5`, ... |
| `nversion` | 108 | `i32` | the format's version: 20140 or 20141 |
| `extra2` | 112 | `bytes[84]` | extra space |
| `origin` | 196 | `f32[3]` | the origin along x, y and z, in angstroms |
| `map` | 208 | `char[4]` | `MAP ` |
| `machst` | 212 | `u8[4]` | the machine stamp: byte 0 is `44` for little-endian data, `11` for big-endian |
| `rms` | 216 | `f32` | the values' RMS deviation from the mean |
| `nlabl` | 220 | `i32` | the labels in use |
| `label` | 224 | `char[80][10]` | ten labels of 80 characters |

The header is followed by the **extended header**, `nsymbt` bytes (none when
`nsymbt` is 0), whose layout `exttyp` names and which this convention does
not decode, and then by the **data**: `nx × ny × nz × b` bytes
([§3](#3-data-types)) at offset `1024 + nsymbt`, the column index varying
fastest, then the row, then the section.

## 3. Data types

| `mode` | name | Zarr data type | bytes per value `b` |
|---|---|---|---|
| 0 | INT8 | `int8` | 1 |
| 1 | INT16 | `int16` | 2 |
| 2 | FLOAT32 | `float32` | 4 |
| 3 | COMPLEX_INT16 | `struct` of `real` and `imag`, each `int16` | 4 |
| 4 | COMPLEX64 | `complex64` | 8 |
| 6 | UINT16 | `uint16` | 2 |
| 12 | FLOAT16 | `float16` | 2 |
| 101 | INT4 | `uint8`, packed | ½, each row starting on a byte |

Mode 0 is `int8`, as the MRC2014 standard says, except in an IMOD file
whose bytes are unsigned. When `mode` is 0 and the `i32` at byte 152 (in the
file's byte order; the 41st byte of `extra2`) is 1146047817 (IMOD's stamp,
`IMOD` as a little-endian integer), the data type is `int8` when either
says the bytes are signed: bit 0 of the `i32` at byte 156 (IMOD's flags) is
set ("1 = bytes are stored as signed (the default as of IMOD 4.9)"), or
`nversion` is from 20140 up to, not including, 21000 ("the best way to
indicate that a byte file is signed is simply to conform with the standard
and set the NVERSION field"; both from
[IMOD's MRC format](https://bio3d.colorado.edu/imod/doc/mrc_format.txt)).
Otherwise the bytes are unsigned (IMOD's default before 4.9), and the data
type is `uint8`, `b = 1`. Reading such a file as `int8` would make every
value over 127 negative. IMOD's own test ends `nversion` at the current year
plus 2; a fixed end keeps the output the same whenever a file is zarrified.
(The other flag bits do not change the data type, and neither does the flag
without the stamp; bit 2 is the origin's sign, [§4.2](#42-scales-units-and-position).)
A `complex64` value is its real part, then its imaginary part, each a
binary32 in the file's byte order.

A mode 3 value is its real part, then its imaginary part, each an `int16` in the file's byte
order. Zarr has no complex integer type, so the array's data type is zarr-extensions'
[`struct`](https://github.com/zarr-developers/zarr-extensions/tree/main/data-types/struct) with the
fields `real` and `imag`.

A mode 101 value is 4 bits, unsigned: a row's first value is the low nibble of its first byte, its
second the high nibble, and so on. A row of odd `nx` ends on a padding nibble, so that every row
starts on a byte and has `⌈nx / 2⌉` bytes, and `B = ⌈nx / 2⌉ × ny × nz` ([§8.1](#81-header)).
The order is zarr-extensions'
[`packbits`](https://github.com/zarr-developers/zarr-extensions/tree/main/codecs/packbits), which is
bit packing, not TIFF's run-length PackBits; the array decodes to one `uint8` a value, from 0 to
15. SerialEM writes this mode for K2 and K3 frames.

## 4. The image

The hierarchy is one image at the root ([§11](#11-images)),
without a name, with one array at path `"0"`: the root `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": A}`, where `A` has
`ome` (`M`, below), `zarr_conventions` and `refkv_zarrified` ([§1](#1-declaration)).

### 4.1 The array

**Kind.** The file is, by `ispg` and `nz`:

| kind | when |
|---|---|
| **volume stack** | `ispg ≥ 401` (the profile has checked that `mz` divides `nz`, [§8.1](#81-header)): `nz / mz` volumes of `mz` sections |
| **image** | `ispg = 0` and `nz = 1` |
| **image stack** | `ispg = 0` and `nz > 1` |
| **volume** | otherwise (any other `ispg`, negative or over 230 included) |

**The axis map.** The sections, rows and columns run along the axes `maps`,
`mapr` and `mapc` name: 1 is `x`, 2 is `y` and 3 is `z`. The map is
**applied** when the three values are a permutation of 1, 2 and 3; then the
sections' axis is named by `maps`, the rows' by `mapr` and the columns' by
`mapc`. Otherwise (a 0, a value out of range, or a value repeated) the
sections' axis is `z`, the rows' `y` and the columns' `x`. The data is
never reordered: the array's axes are the file's dimensions in stored order,
however they are named. (With the standard map `mapc = 1`, `mapr = 2`,
`maps = 3`, the array is `z`, `y`, `x`.)

**Axes.** For an image, the rows' axis then the columns'; for an image stack or a volume, the
sections' axis, the rows' and the columns'; for a volume stack, `t`, then those three. (`t` is
the volume's index in the stack, of type `time`; it is not the acquisition time.)

<a id="type-mrcarray"></a>**`MrcArray`**, the array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[ny, nx]`, `[nz, ny, nx]` or `[nz / mz, mz, ny, nx]`, in the axes' order |
| `data_type` | string | required | from [§3](#3-data-types) |
| `chunk_grid` | object | required | regular, the chunk shape that [§14](#14-source-values-as-arrays) gives (**Chunks**, below) |
| `fill_value` | number, array of number or object | required | 0, `[0, 0]` for `complex64`, or `{"real": 0, "imag": 0}` for mode 3 |
| `codecs` | array of object | required | `[{"name": "bytes", "configuration": {"endian": E}}]`, `E` the file's byte order, or `[{"name": "bytes"}]` for a one-byte data type (`int8`, and IMOD's `uint8`); for mode 101, `[{"name": "packbits", "configuration": {"padding_encoding": "none", "last_bit": 3}}]`. There is no transpose: the stored order is the array's |
| `dimension_names` | array of string | required | the axes |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

**Chunks** ([§14](#14-source-values-as-arrays), contiguous values):
the data is the row-major array `V` of the array's shape, with elements of `b` bytes, at offset
`1024 + nsymbt`. It is cut as contiguous values with the **chunk limit `L = 2^20` bytes**
(1 MiB): blocks of whole volumes or sections when they are small, else blocks of rows of a
section, else runs of a row. The chunk grid, the chunk shape and each chunk's bytes are those
[§14](#14-source-values-as-arrays) gives; an edge chunk along the
cut axis is followed by zero bytes up to the whole chunk.

For example, a `256 × 128` int16 stack of 20 sections (the fixture
`mrc_chunk_sections.mrc`) has sections of 65536 bytes, so `k = ceil(20 /
floor(2^20 / 65536)) = 2` chunks of 10 sections each, the chunk shape
`[10, 128, 256]`. A `1000 × 1100` int8 image of 1100000 bytes, over `L`, is
cut along its rows into 2 chunks of 550 rows, `[550, 1000]`.

**Chunks of mode 101.** The values are cut with elements of one byte, the same limit, as the
safetensors profile cuts a packed tensor ([safetensors.md §8.3](../safetensors/spec.md#83-chunks)): when
`nx` is even and each chunk's first value is the first of a byte, each chunk of values `[s, s + m)`
is the bytes `[v + s / 2, v + (s + m) / 2)`, padded with zero bytes to the whole chunk's. Otherwise,
as for an odd `nx`, whose rows are not one run of bits, there is one chunk per row, its chunk shape
1 along every axis but the columns', each the row's `⌈nx / 2⌉` bytes.

### 4.2 Scales, units and position

**Voxel size.** A number is **valid** if it is finite and positive. The
voxel size along each axis is:

| axis | voxel size | when |
|---|---|---|
| `x` | `cella[0] / mx` | `mx ≥ 1`, `cella[0]` is valid and the quotient is valid |
| `y` | `cella[1] / my` | likewise, with `cella[1]` and `my` |
| `z` | `cella[2] / mz` | likewise, with `cella[2]` and `mz` |

An axis without a valid voxel size has no voxel size.

**Scales.** Each axis's scale and unit:

| axis | scale | unit |
|---|---|---|
| `x`, `y`, `z` (each a spatial axis, wherever the axis map put it) | its voxel size, or 1 when it has none | `angstrom` with a voxel size; none without |
| `t` | 1 | none |

**Translation.** For a volume or a volume stack (`ispg` not 0), when the
three `origin` values are finite and at least one is not 0, the image has a
translation ([§12](#12-units)): the position of
the first value, `p[0]` for `x`, `p[1]` for `y`, `p[2]` for `z`, and 0 for `t`
(each only for the axes present). Otherwise it has none: an image's or an image stack's
`origin` is a phase origin in pixels, not a position, and `nxstart`,
`nystart` and `nzstart`, which crystallographic writers use to place a map
in its unit cell, are not applied ([§7](#7-what-the-layout-does-not-express)); all are in `header`.

**The origin's sign.** The position `p` is `origin`, each 0 written `0` and
not `-0`, except in a file whose origin has IMOD's sign, where it is
`-origin`. A file's origin has IMOD's sign when all of these hold:

- the `i32` at byte 152 is IMOD's stamp ([§3](#3-data-types));
- bit 2 (the value 4) of the `i32` at byte 156, IMOD's flags, is clear;
- `nversion` is not a standard version, from 20140 up to, not including, 21000
  ([§3](#3-data-types)).

| stamp | bit 2 | `nversion` | `p` | who writes it |
|---|---|---|---|---|
| yes | set | any | `origin` | IMOD since 4.11 |
| yes | clear | not standard | `-origin` | IMOD before 4.11 |
| yes | clear | standard | `origin` | other writers that keep IMOD's header words |
| no | any | any | `origin` | every other writer |

MRC2014 ([note 10](https://www.ccpem.ac.uk/mrc_format/mrc2014.php)) gives the
position of a subvolume's first pixel in its parent: `origin` is 100, 120 for a
subvolume cut 100 and 120 in. IMOD defines it the other way, as the position
of the parent's origin relative to the first pixel, so that a subvolume has
negative values, and bit 2 says a file is stored with that sign inverted
([IMOD's MRC format](https://bio3d.colorado.edu/imod/doc/mrc_format.txt)).
The first three rows are what IMOD's own reader does, in `mrc_head_read`. It
reads a standard `nversion` with bit 2 clear as the standard's, since IMOD
writes that version only with bit 2 set.
The last row departs from IMOD's reader, which gives a file without the stamp
and without a standard version IMOD's sign. That file may be from any writer,
and UCSF ChimeraX, like MRC2014, reads it as stored.

### 4.3 Channels

`M` has an `"omero"` member, an [`Omero`](#type-omero), when the data type is
not `complex64` or a mode 3 `struct`, and `dmin` and `dmax` are finite with `dmax > dmin`, and in no other case:
`{"channels": [{"label": "C0", "color": "FFFFFF", "active": true, "window":
{"min": dmin, "max": dmax, "start": dmin, "end": dmax}}]}`, one channel
(an [`OmeroChannel`](#type-omerochannel)) whatever the kind of file.

## 5. Source metadata

The root's source metadata `S` ([§9](#9-attributes))
is an object with the members of [§5.1](#51-the-root), in that order,
translated by [§13](#13-source-metadata-as-json).
Everything the file holds is in its bytes, which the hierarchy references at
`refkv_source/file` ([§15](#15-the-sources-bytes)).

### 5.1 The root

<a id="type-mrcroot"></a>**`MrcRoot`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `byte_order` | string | required | `"little"` or `"big"` |
| `kind` | string | required | `"image"`, `"image_stack"`, `"volume"` or `"volume_stack"` ([§4.1](#41-the-array)) |
| `data_type` | string | required | the Zarr data type of [§3](#3-data-types) (`uint8` for a mode 0 file that [§3](#3-data-types) reads as unsigned, and for mode 101) |
| `header` | [`MrcHeader`](#type-mrcheader) | required | every field of the header |
| `axis_map` | [`MrcAxisMap`](#type-mrcaxismap) | required | whether the axis map named the axes ([§4.1](#41-the-array)) |
| `voxel_size` | [`MrcVoxelSize`](#type-mrcvoxelsize) | optional | the voxel size in angstroms ([§4.2](#42-scales-units-and-position)), present when every axis has one |
| `gzip` | [`MrcGzip`](#type-mrcgzip) | optional | present when the file is gzipped whole ([§8.4](#84-gzipped-files)) |

<a id="type-mrcheader"></a>**`MrcHeader`**: an object with one member per field of
[§2](#2-the-header), in its order and named as there, whose type is the field's (the first row
that matches it applies):

| field's type | member's type | value |
|---|---|---|
| `char[k]` | [`Text`](#type-text) | its bytes up to the first NUL, as a text value; `label` (`char[80][10]`) is an array of ten such values |
| `bytes[k]` | [`Base64`](#type-base64) | the string of its base64 encoding |
| `u8[4]` (`machst`) | array of integer | 4 integers |
| `i32` | [`Integer`](#type-integer) | the field's value |
| `f32` | [`Float`](#type-float) or [`MrcBits`](#type-mrcbits) | the field's value, or its bits when a JSON number or `"NaN"` does not keep them (below) |
| `T[k]` (`cella`, `cellb`, `origin`: the `f32[3]` fields) | array of `T`'s type | `k` values |

<a id="type-mrcbits"></a>**`MrcBits`**, a float (`f32`) value whose bits a JSON number or
`"NaN"` does not keep:

| member | type | presence | value |
|---|---|---|---|
| `bits` | string | required | `H`, its IEEE 754 bits as 8 lowercase hexadecimal digits, most significant first, whatever the file's byte order |

These values are a negative zero (`80000000`), and every NaN but the canonical one
(`7fc00000`), which `"NaN"` stands for. (The header's bytes, those after a text field's first
NUL included, are also the first 1024 bytes of `refkv_source/file`, but in a file gzipped whole
([§8.4](#84-gzipped-files)), whose bytes do not show the header: `MrcRoot` is all that holds it.)

<a id="type-mrcaxismap"></a>**`MrcAxisMap`**:

| member | type | presence | value |
|---|---|---|---|
| `applied` | boolean | required | `A`, whether the axis map named the axes ([§4.1](#41-the-array)) |

<a id="type-mrcvoxelsize"></a>**`MrcVoxelSize`**, the voxel size in angstroms
([§4.2](#42-scales-units-and-position)):

| member | type | presence | value |
|---|---|---|---|
| `x` | number | required | `sx`, along `x` |
| `y` | number | required | `sy`, along `y` |
| `z` | number | required | `sz`, along `z` |

`header` holds every field as stored, including those the layout does not
use (`nxstart`, `cellb`, `ispg`, `nversion`, the statistics, the labels), so
that a reader who needs, say, the cell angles or IMOD's flags finds it here.
`kind`, `data_type`, `axis_map` and `voxel_size` are derived from `header`;
they are there so that a reader need not repeat the rules of [§4](#4-the-image).

## 6. Example

A little-endian volume at `https://example.org/map.mrc` (the fixture
`formats/mrc/fixtures/mrc_volume_float32_le.mrc`) holds a float32 `4 × 3 × 2`
volume in a `6 × 4.5 × 3` angstrom cell (a voxel size of 1.5 angstroms),
with the origin `(-1.5, 2, 7.25)` and the values from −100 to 150. Its root
`zarr.json` has these attributes (`extra2`, 84 zero bytes, elided):

```json
{
  "ome": {
    "version": "0.5",
    "multiscales": [{
      "axes": [
        {"name": "z", "type": "space", "unit": "angstrom"},
        {"name": "y", "type": "space", "unit": "angstrom"},
        {"name": "x", "type": "space", "unit": "angstrom"}
      ],
      "datasets": [{"path": "0", "coordinateTransformations": [
        {"type": "scale", "scale": [1.5, 1.5, 1.5]},
        {"type": "translation", "translation": [7.25, 2.0, -1.5]}
      ]}]
    }],
    "omero": {"channels": [{"label": "C0", "color": "FFFFFF", "active": true,
                            "window": {"min": -100.0, "max": 150.0, "start": -100.0, "end": 150.0}}]}
  },
  "zarr_conventions": [{
    "uuid": "2aacd010-2ed1-4748-bc3c-5dd5e840bbce",
    "schema_url": "https://d-v-b.github.io/refkv/conventions/mrc/schema.json",
    "spec_url": "https://d-v-b.github.io/refkv/conventions/mrc/",
    "name": "refkv_zarrified",
    "description": "The Zarr layout of a MRC source zarrified by refkv, and the source's metadata"
  }],
  "refkv_zarrified": {
    "profile": "mrc",
    "version": 0,
    "source": {"url": "https://example.org/map.mrc", "size": 1120},
    "mrc": {
      "byte_order": "little",
      "kind": "volume",
      "data_type": "float32",
      "header": {
        "nx": 4, "ny": 3, "nz": 2, "mode": 2,
        "nxstart": 0, "nystart": 0, "nzstart": 0,
        "mx": 4, "my": 3, "mz": 2,
        "cella": [6.0, 4.5, 3.0], "cellb": [90.0, 90.0, 90.0],
        "mapc": 1, "mapr": 2, "maps": 3,
        "dmin": -100.0, "dmax": 150.0, "dmean": 3.5,
        "ispg": 1, "nsymbt": 0,
        "extra1": "AAAAAAAAAAA=", "exttyp": "", "nversion": 20140, "extra2": "AAAA...",
        "origin": [-1.5, 2.0, 7.25],
        "map": "MAP ", "machst": [68, 68, 0, 0],
        "rms": 12.0, "nlabl": 2,
        "label": ["a float32 volume", "two labels", "", "", "", "", "", "", "", ""]
      },
      "axis_map": {"applied": true},
      "voxel_size": {"x": 1.5, "y": 1.5, "z": 1.5}
    }
  }
}
```

(The labels are shown trimmed; a label's text keeps the spaces that pad it
to 80 characters.) Its array has the chunk shape `[2, 3, 4]`: its 96 bytes
are a single chunk, `0/c/0/0/0`, the range `(1024, 96)` of source 0.

A volume whose columns run along `z` and whose sections run along `x`
(`mapc = 3`, `mapr = 2`, `maps = 1`; the fixture `mrc_axis_map_permuted.mrc`)
has the axes `x`, `y`, `z`, the shape `[nz, ny, nx]`, and the voxel sizes
and origin of `x`, `y` and `z` on those axes.

## 7. What the layout does not express

This section is informative. OME-NGFF 0.5 places an image by a scale and a
translation per axis, names its axes as space, time or channel, and has no
per-index coordinates, so several things an MRC header or extended header
says have no expression in the layout. They are all kept in `header`
([§5.1](#51-the-root)) or in the file's bytes ([§5](#5-source-metadata)), and a
reader that needs them must read them there.

- **The unit cell's angles** (`cellb`). Angles other than 90° make the grid
  non-orthogonal: a shear, which a scale and a translation cannot express.
  The layout uses `cella` and the grid for the scales as if the cell were
  orthogonal; a map of a monoclinic or triclinic crystal is shown skewed.
- **The space group** (`ispg` from 1 to 230) and the symmetry operators of a
  `CCP4` extended header: crystallographic symmetry and the periodicity of
  the map. The layout has no notion of either; `ispg` serves it only to tell
  a volume from a stack.
- **Where a sub-volume sits**. `nxstart`, `nystart` and `nzstart` place the
  map's first voxel in the unit-cell grid, in grid units, and `origin`
  places it in angstroms. Writers differ on which they set, and how, and a
  hierarchy has one translation; the layout applies `origin` for volumes
  only ([§4.2](#42-scales-units-and-position)), as MRC2014 directs for EM
  data, and applies the starts never. A map that an older writer placed by
  its starts alone is shown at the origin. A file IMOD wrote before it had
  a stamp, whose origin has IMOD's sign and nothing to say so, is placed on
  the other side of its first pixel ([§4.2](#42-scales-units-and-position)).
- **What a stack's index means**. The sections of an image stack (`ispg`
  0) are independent images, such as micrographs, a tilt series or
  particles, and the volumes of a volume stack are independent volumes; the
  layout names the one `z` (a space axis) and the other `t` (a time axis)
  because the OME-NGFF axis types offer nothing closer. `kind` says which
  it is.
- **Per-section metadata**. `FEI1`, `FEI2`, `SERI` and `AGAR` extended
  headers hold a record per section (tilt angle, stage position, dose,
  defocus, the pixel size of each frame); the layout does not decode them,
  and OME-NGFF has no place for a value per index anyway.
- **An image's phase origin** (`origin` with `ispg` 0), in pixels: not a
  position.
- **The statistics** `dmean` and `rms`, the labels, the format version
  `nversion` (except that it can decide a mode 0 file's data type,
  [§3](#3-data-types), and the origin's sign,
  [§4.2](#42-scales-units-and-position)), and the extra space (IMOD's own
  fields among them, except the signed-byte flag, [§3](#3-data-types), and
  the origin's sign, [§4.2](#42-scales-units-and-position)).
- **Half-complex transforms**. A mode 4 file is usually a Fourier transform
  of a real volume holding half the spectrum (`nx = N / 2 + 1`); the layout
  gives the data type, `complex64`, not the meaning.

# Part 2. The profile

The MRC profile of [spec/zarrify.md](../../spec/zarrify.md) is [§8](#8-mrc-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 8. MRC profile

### 8.1 Header

The input is an MRC2014 file, which its **signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/mrc/profile.json](../../formats/mrc/profile.json))
chose: bytes 208–210 of `H` are `4D 41 50` (`MAP`). Its header is the first 1024 bytes of the
file ([the convention §2](#2-the-header)); a file shorter than 1024 bytes
is rejected. The file is **little-endian** if byte 212 (the first byte of
`machst`) is `44`, and **big-endian** if it is `11`; any other value is
rejected. Every field is read in that byte order, at the offset and with
the type that [the convention §2](#2-the-header) gives it. (The second
stamp byte, `44` or `41` for little-endian data in different writers, and
the fourth byte of `map`, a space or a NUL, are not checked.)

**Checks.** The input is rejected unless all of these hold, checked in this
order:

- **Dimensions:** `nx`, `ny` and `nz` are each at least 1.
- **Mode:** `mode` is in the table of [the convention §3](#3-data-types); any
  other value is unknown.
- **Extended header:** `nsymbt` is not negative, and `1024 + nsymbt` is at
  most the file's size.
- **Volume stack:** if `ispg ≥ 401`, `mz` is at least 1 and divides `nz`.
- **Data size:** `B = nx × ny × nz × b` (for mode 101, `⌈nx / 2⌉ × ny × nz`) computed exactly is at most
  2^53 − 1, and `1024 + nsymbt + B` is at most the file's size.

Every check applies whatever the other fields hold. No other field is
checked: the values the layout uses ([the convention §4](#4-the-image)) only change the
output as the convention says, and never reject the input. A file whose `map` field is not `MAP`,
and a file shorter than 212 bytes, are rejected by [§1.2](../../spec/zarrify.md#12-input). A gzipped map
is read as [§8.4](#84-gzipped-files) says.

**The extended header** is never read: the data starts at `1024 + nsymbt` whatever it holds.

### 8.2 Chunks

The data is `B` contiguous bytes at offset `v = 1024 + nsymbt`, the column
index varying fastest: the value at column `i`, row `j` and section `k`
starts at byte `v + ((k × ny + j) × nx + i) × b`. It is the array `V` of
[the convention §4.1](#41-the-array), row-major at offset `v`.

Every chunk of the convention's array is present. The chunk with coords
`c` (in the array's axis order), at `0/c/<coords>`, is the chunk of `V`
with those coords, and is referenced as [§14](#14-source-values-as-arrays)
references a chunk of contiguous values (with the chunk limit 2^20 bytes):
one range of source 0, the chunk's bytes in the file, followed for an edge
chunk by its zero padding. Where [§14](#14-source-values-as-arrays) makes that padding a literal
range, it is instead the range `(1, 0, p)` of the output's **zero data
source** ([§1.2](../../spec/zarrify.md#12-input)), `p` the padding's bytes: the
source holds as many zero bytes as the most padding any reference of the
output holds. Where [§14](#14-source-values-as-arrays) copies the chunk (when its reference, with
the padding as a literal range, would not fit in a payload), the chunk is
copied, with its padding. The ranges lie within the file (by the data size
check). The output's source table is source 0, followed by the zero data
source when a reference is padded; it has no other data source.

<a id="type-mrcchunk"></a>**`MrcChunk`**, the chunk of `V` that starts `o` bytes into the
data and holds `l` of its bytes, padded with `p` zero bytes
(by [§14](#14-source-values-as-arrays), for the chunk at
`(i_0, …, i_{a−1}, q, 0, …, 0)`, `o` is the offset it gives the chunk's bytes, `l = m × s_a`
and `p = (c − m) × s_a`, which is 0 but for an edge chunk along the cut axis):

| part | range | presence | value |
|---|---|---|---|
| the values | source range `(0, v + o, l)` | required | the chunk's bytes in the file |
| the padding | source range `(1, 0, p)` | optional | when `p > 0`: the first `p` bytes of the zero data source |

Where [§14](#14-source-values-as-arrays) copies the chunk, it is
instead `bytes`: the `l` bytes and the `p` zero bytes.

The dataset layout ([mrc-dataset.md](../mrc-dataset/spec.md)) is written from the same
read: its data variable's chunks are these chunks again, entry for entry,
and its coordinates are deflated index chunks, bytes entries. The archive has no other entries than the
root's and the array's `zarr.json`, the array's chunks, the dataset's
documents and chunks, and the reference to the file's bytes
([§15](#15-the-sources-bytes)).

### 8.3 Summary

This section is informative. Both implementations print a one-line JSON
summary, with these members:

| member | value |
|---|---|
| `kind` | `"image"`, `"image_stack"`, `"volume"` or `"volume_stack"` |
| `byteOrder` | `"little"` or `"big"` |
| `mode` | the header's `mode` |
| `dataType` | the array's data type |
| `sizes` | each axis's size |
| `chunkShape` | the array's chunk shape, in its axis order |
| `chunks` | the number of the array's chunks |
| `voxelSize` | `[sx, sy, sz]` when every axis has one, else `null` |
| `translation` | whether the image has one |
| `axisMap` | whether the map was applied |
| `extendedHeader` | `nsymbt` |
| `extendedType` | `exttyp` as text |
| `layouts` | `["dataset"]`, or `[]` without the dataset layout |
| `gzip` | `true`, when the file is gzipped whole; otherwise absent |

### 8.4 Gzipped files

A file gzipped whole is one gzip member (RFC 1952) that holds an MRC file, as the EMDB distributes
its maps (`.map.gz`). This profile reads it ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input),
**Choosing the profile**: the signature of [§8.1](#81-header) holds of what the file's first bytes
inflate to). **`S`** is the stream, those bytes the member holds. Every check of [§8.1](#81-header)
is made of `S` as of a file, but that nothing bounds `1024 + nsymbt + B` but the trailer's check
below, and a file is too short when `S` is.

**Reads.** The file's first bytes, doubling from 64 KiB until they inflate to the first 1024 bytes
of `S`, and the last 4 bytes of the file, its trailer's `ISIZE`. The first bytes are at most 16 MiB
(2^24), the budget `mrc.gzip_window`, a limit a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): past it the input is refused, `budget:
the gzip stream's first 1024 bytes are not within the file's first <limit> bytes (limit
"mrc.gzip_window")`. A stream that ends before 1024 bytes is read to where it ends. No other byte
is inflated: the extended header is not read ([§8.1](#81-header)).

**The trailer.** The input is rejected when `ISIZE`, the stream's size modulo 2^32, is not `(1024 +
nsymbt + B) mod 2^32`: `the gzip trailer records a stream of <ISIZE> bytes modulo 2^32, not the
<1024 + nsymbt + B> of the header and the data: bytes after the data, or a file of several gzip
members, which a chunk cannot decode`. A `bytes` codec refuses a chunk of another length than the
array's, and several members are what `bgzip` writes: its last trailer records its last block's
size.

**A packed mode.** The input is rejected when the mode is packed ([§3](#3-data-types)) and `nx × bits`
is not a multiple of 8: `a gzipped file of <bits>-bit values and odd nx = <nx>, whose rows each start
on a byte, which one chunk cannot decode`. The rows of such a file are not one run of bits, and the
stream cannot be cut into the rows [§4.1](#41-the-array) would give it. This rejection is an
output's (of this convention): refkv's convention makes it of the description
([§8.5](#85-the-description)), and the parser reads such a file.

**The array** is `V` as [§4.1](#41-the-array) says, in **one chunk of the whole array**: its chunk
shape is the array's shape, and its codecs are `bytes` (`packbits` for a packed mode,
[§4.1](#41-the-array)), then:

| codec | when |
|---|---|
| `{"name": "refkv.skip", "configuration": {"length": k}}` | always: `k = 1024 + nsymbt`. It passes over the header and the extended header |
| `{"name": "gzip", "configuration": {"level": 6}}` | always: its level, which decoding ignores, is written as refkv writes its own gzip chunks' |

The dataset layout's data variable has the same codecs and the same chunk.

<a id="type-mrcgzipchunk"></a>**`MrcGzipChunk`**, the array's one chunk, `0/c/0/.../0`:

| part | range | presence | value |
|---|---|---|---|
| the stream | source range `(0, 0, size)` | required | the whole file, which the `gzip` codec decodes |

<a id="type-mrcgzip"></a>**`MrcGzip`**:

| member | type | presence | value |
|---|---|---|---|
| `skip` | integer | required | `1024 + nsymbt` |

**The cost is reads.** Nothing is copied and every value is exact, but the chunk is coarse: a
gzip stream has no index, so a reader inflates the whole stream to read any value, even one slice,
holds the whole array in memory to do so, and reads it with no concurrency. Zarrifying stays cheap,
since only the start of the stream is inflated. A reader that needs random access to a large
volume should decompress the file once and zarrify that, which gives chunks of at most 1 MiB.

### 8.5 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the file: what it found of the file's known structures,
in MRC's own terms, for a projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). Its JSON Schema is
[mrc/description.json](description.json). It holds none of an output's decisions: the data type
of a mode ([§3](#3-data-types)), the kind of file, its axes and their order, the voxel size and the
position ([§4](#4-the-image)), the chunks ([§8.2](#82-chunks)) and the root's source metadata
([§5](#5-source-metadata)) are the projection's.

It is a JSON object with these members:

| member | value |
|---|---|
| `byte_order` | `little` or `big`, as the machine stamp gives it ([§8.1](#81-header)) |
| `header` | every field of the header, as [`MrcHeader`](#type-mrcheader) gives it |
| `data` | the data's range: `offset`, `1024 + nsymbt`, and `bytes`, its size `B` ([§8.1](#81-header)); of a gzipped file ([§8.4](#84-gzipped-files)), in the stream `S` |
| `gzip` | of a gzipped file only: `skip`, `1024 + nsymbt`, and `head`, the first 1024 bytes of `S`, the header, as lowercase hexadecimal |
| `elements` | the ids of its IR elements ([formats/mrc/source-model.md](source-model.md)) by name: `data`, and of a file that is not gzipped, `header` and, when `nsymbt > 0`, `extended` |

The array's stored description is keyed by `header`, or of a gzipped file by `data`, the stream
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). The projection reads the header
from the IR's `header` value, or a gzipped file's from `gzip.head`, and makes every decision of
[§3](#3-data-types), [§4](#4-the-image), [§5](#5-source-metadata) and [§8.2](#82-chunks) from it.

The parser decides no data type of an output: the `data` element's form gives the mode, not a
data type of [§3](#3-data-types) ([formats/mrc/source-model.md](source-model.md)). The rejection of
a gzipped file of a packed mode is an output's, and refkv's convention makes it of the description
([§8.4](#84-gzipped-files)). The trailer's check ([§8.4](#84-gzipped-files)) is the parser's.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 9. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata: in this
convention, none does, since the array has no attributes ([§1](#1-declaration)). (The group
`dataset` declares the MRC dataset convention, not this one, [§16](#16-dataset-layouts).) A node
that declares it has, in its attributes, the members of a
<a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) | required | the property (below) |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "mrc", "version": N, "source": {"url": "<U>", "size": Z}, "layouts": {"dataset": "dataset"}, "mrc": S}
```

`N` is the convention's version, and `S` is the root's **source metadata**, an object whose
content [§5](#5-source-metadata) specifies: what the file's header holds, translated by
[§13](#13-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"mrc"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `layouts` | object of string | optional | present only when the archive also holds the source under the dataset layout ([§16](#16-dataset-layouts)), after `source`: `{"dataset": "dataset"}`, its key naming the layout and its value the path of its node below the root, without a trailing `/` |
| `"mrc"` | [`MrcRoot`](#type-mrcroot) | required | `S`, the root's source metadata ([§5.1](#51-the-root)) |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the file |
| `size` | integer | required | `Z`, the file's size in bytes (of a gzipped file, the gzip file's), after `url` ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§15](#15-the-sources-bytes)) |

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
source's metadata that grows with the data and the source's values kept as arrays. This convention
keeps neither (the extended header's records are in the file's bytes, not decoded), so the node's
`zarr.json`, which exists only when it has source metadata or arrays, does not exist. The
references to the source's bytes are under it, as keys that are not nodes
([§15](#15-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where the convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§11](#11-images)) | the image, the root |
| the CF attributes | [§16](#16-dataset-layouts) | the dataset layout's variables |
| `zarr_conventions` | [`Declaration`](#type-declaration) | the root, and the group `dataset` |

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
`<array path>/c/<i0>/<i1>/...`. A chunk whose data the file does not contain has no entry (it
reads as the fill value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string or object | required | a Zarr v3 data type, by the file's `mode` ([§3](#3-data-types)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis ([§4.1](#41-the-array), [§8.4](#84-gzipped-files)) |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number, array of number or object | required | `0`, or the zero of a complex data type ([§4.1](#41-the-array)) |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` ([§1](#1-declaration)); the dataset layout's variables have the CF attributes of [mrc-dataset.md](../mrc-dataset/spec.md) instead |

[`MrcArray`](#type-mrcarray) names the array's type after this one, by the members it gives; the
members it does not name are as here.

**Axes.** An image's axes are named from `t` (time), `c` (channel), `z`, `y`, `x` (space). This
convention's are [§4.1](#41-the-array)'s: `t` first for a volume stack, then the spatial axes the
axis map names, in the file's stored order; there is no `c`.

**Codecs.** `codecs` is, in this order:

| codec | when |
|---|---|
| `{"name": "bytes"}` (no `configuration`) | a 1-byte data type |
| `{"name": "bytes", "configuration": {"endian": E}}`, `E` `"little"` or `"big"`, the file's byte order | a larger data type |
| `{"name": "packbits", "configuration": {"padding_encoding": "none", "last_bit": 3}}`, in the place of `bytes` | mode 101 ([§3](#3-data-types)): zarr-extensions' bit packing, not TIFF's run-length PackBits |
| `{"name": "refkv.skip", "configuration": {"length": k}}` | a gzipped file ([§8.4](#84-gzipped-files)) |
| `{"name": "gzip", "configuration": {"level": 6}}` | a gzipped file, after `refkv.skip` |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own, the zarr-extensions registry's, or refkv's own, which are named
`refkv.<codec>`:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `gzip` | zarr-python | zarr-python |  |
| `packbits` | zarr-extensions | refkv |  |
| `refkv.skip` | refkv | refkv | [npy.md §4.4](../npy/spec.md#44-the-refkvskip-codec) |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says (no codec of the others drops the header and extended header that a gzipped file's stream
inflates to). refkv's Python package provides its own codecs to zarr-python through the
`zarr.codecs` entry points.

## 11. Images

The root is an image: a group whose `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M}}`, where `M` is the OME-NGFF 0.5
object below. The image's other attributes are those of [§9](#9-attributes) (the convention's
declaration and property), and no other member is allowed. `M` is:

```json
{
  "version": "0.5",
  "multiscales": [{
    "axes": [{"name": "z", "type": "space", "unit": "angstrom"}, ...],
    "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [...]}]}]
  }]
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
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`, only where [§4.3](#43-channels) says so |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the array, in its order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | one level, the array `0` |

The multiscale has no `name`.

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"t"`, `"z"`, `"y"` or `"x"` (**Axes**, [§10](#10-arrays)) |
| `type` | string | required | `"time"` for `t`, `"space"` for the others |
| `unit` | string | optional | `"angstrom"` ([§12](#12-units)), only where [§4.2](#42-scales-units-and-position) gives it |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | `"0"` |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), followed by a [`Translation`](#type-translation) only where [§4.2](#42-scales-units-and-position) gives one |

<a id="type-scale"></a>**`Scale`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"scale"` |
| `scale` | array of number | required | one number per axis |

<a id="type-translation"></a>**`Translation`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"translation"` |
| `translation` | array of number | required | one number per axis ([§12](#12-units), **Translations**) |

<a id="type-omero"></a>**`Omero`**:

| member | type | presence | value |
|---|---|---|---|
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one channel ([§4.3](#43-channels)) |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name, `"C0"` |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB`: `"FFFFFF"` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | required | the window of [§4.3](#43-channels) |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

## 12. Units

The unit of a spatial axis with a voxel size is the OME-NGFF unit `angstrom`
([§4.2](#42-scales-units-and-position)), in which the header gives the cell and the origin.

**Translations.** Where the convention places the image in space ([§4.2](#42-scales-units-and-position)),
the translation applies to every level, and is 0 for every axis it does not name (`t`).

## 13. Source metadata as JSON

[§5](#5-source-metadata) lists the header's fields and how each becomes a member of `S`. Unless it
says otherwise:

- **Names.** A field's member is named as the MRC2014 standard names the field, and members appear
  in the order the section lists them. A field the source does not have is absent (not `null`). The
  order of an object's members is not significant: producers compare JSON values
  ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)), and a JavaScript producer
  cannot keep integer-like names in place.
- **Values** become JSON by their kind, as the table says; this document names these types in its
  own tables:

  | kind of value | type | JSON |
  |---|---|---|
  | an integer | <a id="type-integer"></a>`Integer` | a JSON integer (an optional `-` and decimal digits, without a fraction or an exponent) of its exact value, whatever its magnitude |
  | a floating-point number | <a id="type-float"></a>`Float` | a number, the source's value converted to binary64 exactly (a binary32 value included); NaN, +∞ and −∞ are the strings `"NaN"`, `"Infinity"` and `"-Infinity"`, as Zarr fill values are. −0 may be written as `0` or `-0.0`; the two are equal (the header's fields write −0, and every NaN but the canonical one, as an [`MrcBits`](#type-mrcbits) instead, [§5.1](#51-the-root)) |
  | a text field | <a id="type-text"></a>`Text` | a **text value**: a string, or the object `{"latin1": T}` (below) |
  | an array of values | `array of T` | an array, in order |
  | opaque bytes (binary fields the convention does not decode) | <a id="type-base64"></a>`Base64` | the string of their base64 encoding (RFC 4648 §4, with padding) |

- **Text values.** A fixed-size character field's text is its bytes up to the first NUL (all of
  them if there is none). If the bytes are valid UTF-8, the text value is the JSON string they
  encode. Otherwise it is the object `{"latin1": T}`, where `T` is the string in which each byte
  `b` is the code point U+00`bb` (ISO 8859-1, not windows-1252, which some decoders give for that
  label). The tag keeps two byte strings that would read alike apart (`C3 A9` is `"é"`, `E9` is
  `{"latin1": "é"}`), so the bytes can always be recovered.

Producers compare these as JSON values: numbers by their values (an integer exactly, every digit),
strings by their characters ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)). An
integer of the source's binary fields is within its field's width.

## 14. Source values as arrays

This convention keeps none of the source's values as arrays of the source metadata node. The data
([§4.1](#41-the-array)) is cut as **contiguous values**, by the rule below, with the chunk limit
2^20 bytes.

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

## 15. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by the MRC2014
standard. An MRC source is a file ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), gzipped whole
or not ([§8.4](#84-gzipped-files)): the entry `refkv_source/file` is a reference whose single range
is `(0, 0, Z)`, the whole file, `Z` its size, and the root's [`Source`](#type-source) has the
member `size`, `Z`. There is no such entry when `Z` is 0.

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
below it would reject the input; this convention's nodes are the root, `0` and the dataset layout's,
under `dataset`, so none is there.

## 16. Dataset layouts

The image ([§11](#11-images)) serves viewers; the file is also presented, in the same hierarchy, as
a **dataset**: a group that xarray and other labeled-array readers open as a dataset, whose arrays
are its data variables and coordinate variables, with dimensions named by `dimension_names` and
coordinates that give each index a position. The two layouts reference the same bytes of the
source; neither copies the other's chunks. The dataset is the MRC dataset convention's, a
convention of its own, `mrc-dataset`, with its own UUID, schema and document
([mrc-dataset.md](../mrc-dataset/spec.md)), which specifies the layout's variables and where each comes
from.

**The node.** The dataset is the child group `dataset` of the root, unless a zarrifier writes the
image layout alone ([§1](#1-declaration)). The root names it in `layouts` ([§9](#9-attributes)).
The group declares the dataset convention as the root declares this one: its `refkv_zarrified`
has `profile` (`mrc-dataset`), `version`, `source` and the source metadata member `"mrc-dataset"`,
so that the group describes itself when it is copied out of the hierarchy. OME-NGFF readers
ignore it, as they do `refkv_source`. The group has no source metadata node of its own: the
references to the source's bytes ([§15](#15-the-sources-bytes)) are the root's `refkv_source`,
which a copied-out group no longer has.

**Variables.** The dataset's data variable has the shape, data type, chunk grid and codecs of the
array `0`, and its chunks are the same references as that array's chunks, range for range (an edge
chunk's copy is copied again) ([mrc-dataset.md §2](../mrc-dataset/spec.md#2-the-data-variable)).
