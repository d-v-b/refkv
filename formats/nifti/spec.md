# NIfTI

The Zarr layout of a NIfTI-1 or NIfTI-2 single file (`.nii`), gzipped or not (`.nii.gz`), or
header-and-image pair (`.hdr` and `.img`), and the translation of its header into JSON. The rules
every refkv convention may follow that this one follows are stated for it in
[Part 3](#part-3-the-conventions-general-rules). How refkv produces this layout as a reference store, and which files it
accepts, is the NIfTI profile, [Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `06e5809d-4d54-4b72-afd0-6bf61a7b4c85` ·
Schema: [schema.json](schema.json)

Changes: [changes/nifti/](changes/), one file per change.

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
   that is large, or that grows with the data, is on the source metadata node ([§8](#8-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`ImageGroup`](#type-imagegroup) | the root: the image ([§4](#4-the-image)) |
| `zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | `M`: one level, the array `0`, with the scales and translation of [§4.3](#43-scales-units-and-position), and `omero` as [§4.4](#44-channels) says |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"nifti"`, `version` the convention's version, `source.url` the file's URL (of a pair, its header file's), and a file input's size as `source.size` |
| `zarr.json#/attributes/refkv_zarrified/nifti` | attribute | [`NiftiRoot`](#type-niftiroot) | the root's source metadata ([§5.1](#51-the-root)) |
| `0/zarr.json` | array | [`NiftiArray`](#type-niftiarray) | the voxels ([§4.1](#41-the-array)) |
| `0/c/<coords>` | chunk | [`NiftiChunk`](#type-niftichunk) or [`NiftiGzipChunk`](#type-niftigzipchunk) | every chunk of the array ([§7.2](#72-chunks)), or the one chunk of a gzipped file ([§7.4](#74-gzipped-files)) |
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | a pair's ([§7.5](#75-header-and-image-pairs)) source metadata node, present when its image file is empty: its member `empty` ([the source's entries](#table-source)) |
| `refkv_source/file` | object | the reference `(0, 0, Z)`, `Z` the file's size | [the source's entries](#table-source): a file input's bytes, whole ([§5](#5-source-metadata)) |
| `refkv_source/objects/<k>` | object | the reference `(i, 0, s)`, `i` the object's source | [the source's entries](#table-source): a pair's header file, and its image file unless a chunk references it whole ([§7.5](#75-header-and-image-pairs)) |

| placeholder | value |
|---|---|
| `<coords>` | the chunk's coordinates along the array's axes, in decimal, one key segment each: `<t>/<c>/<z>/<y>/<x>`, each only for the axes present (so it stands for two to five segments) |
| `<k>` | a file's key, escaped ([§14](#14-the-sources-bytes)) |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source
metadata of [§5.1](#51-the-root) as the member `"nifti"`, and so does a pair's `refkv_source` when
it has source metadata ([§14](#14-the-sources-bytes)). Its CMO is:

```json
{
  "uuid": "06e5809d-4d54-4b72-afd0-6bf61a7b4c85",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/nifti/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/nifti/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a NIfTI source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO, with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"06e5809d-4d54-4b72-afd0-6bf61a7b4c85"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/nifti/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-nifti-v<N>/formats/nifti/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/nifti/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-nifti-v<N>/formats/nifti/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a NIfTI source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, and what the URLs of each name, are those of
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**.

The array has no attributes.

## 2. The header

The file's **header** is its first `L` bytes, `L = 348` for NIfTI-1 and
`L = 540` for NIfTI-2, in the file's byte order (the one in which
`sizeof_hdr` reads as `L`). Its fields, in the order of the file, are those
of the NIfTI-1 and NIfTI-2 standards (`nifti1.h`, `nifti2.h`), at these byte
offsets. Their types:

| type | value |
|---|---|
| `i16`, `i32`, `i64` | a two's complement integer |
| `u8` | an unsigned byte |
| `f32`, `f64` | an IEEE 754 binary32 or binary64 number (an `f32` value is converted to binary64 exactly) |
| `char[k]` | `k` bytes of text |
| `T[k]` | `k` consecutive values of type `T`, indexed from 0 |

NIfTI-1:

| field | offset | type |
|---|---|---|
| `sizeof_hdr` | 0 | `i32` |
| `data_type` | 4 | `char[10]` |
| `db_name` | 14 | `char[18]` |
| `extents` | 32 | `i32` |
| `session_error` | 36 | `i16` |
| `regular` | 38 | `char[1]` |
| `dim_info` | 39 | `u8` |
| `dim` | 40 | `i16[8]` |
| `intent_p1` | 56 | `f32` |
| `intent_p2` | 60 | `f32` |
| `intent_p3` | 64 | `f32` |
| `intent_code` | 68 | `i16` |
| `datatype` | 70 | `i16` |
| `bitpix` | 72 | `i16` |
| `slice_start` | 74 | `i16` |
| `pixdim` | 76 | `f32[8]` |
| `vox_offset` | 108 | `f32` |
| `scl_slope` | 112 | `f32` |
| `scl_inter` | 116 | `f32` |
| `slice_end` | 120 | `i16` |
| `slice_code` | 122 | `u8` |
| `xyzt_units` | 123 | `u8` |
| `cal_max` | 124 | `f32` |
| `cal_min` | 128 | `f32` |
| `slice_duration` | 132 | `f32` |
| `toffset` | 136 | `f32` |
| `glmax` | 140 | `i32` |
| `glmin` | 144 | `i32` |
| `descrip` | 148 | `char[80]` |
| `aux_file` | 228 | `char[24]` |
| `qform_code` | 252 | `i16` |
| `sform_code` | 254 | `i16` |
| `quatern_b` | 256 | `f32` |
| `quatern_c` | 260 | `f32` |
| `quatern_d` | 264 | `f32` |
| `qoffset_x` | 268 | `f32` |
| `qoffset_y` | 272 | `f32` |
| `qoffset_z` | 276 | `f32` |
| `srow_x` | 280 | `f32[4]` |
| `srow_y` | 296 | `f32[4]` |
| `srow_z` | 312 | `f32[4]` |
| `intent_name` | 328 | `char[16]` |
| `magic` | 344 | `char[4]` |
NIfTI-2:

| field | offset | type |
|---|---|---|
| `sizeof_hdr` | 0 | `i32` |
| `magic` | 4 | `char[8]` |
| `datatype` | 12 | `i16` |
| `bitpix` | 14 | `i16` |
| `dim` | 16 | `i64[8]` |
| `intent_p1` | 80 | `f64` |
| `intent_p2` | 88 | `f64` |
| `intent_p3` | 96 | `f64` |
| `pixdim` | 104 | `f64[8]` |
| `vox_offset` | 168 | `i64` |
| `scl_slope` | 176 | `f64` |
| `scl_inter` | 184 | `f64` |
| `cal_max` | 192 | `f64` |
| `cal_min` | 200 | `f64` |
| `slice_duration` | 208 | `f64` |
| `toffset` | 216 | `f64` |
| `slice_start` | 224 | `i64` |
| `slice_end` | 232 | `i64` |
| `descrip` | 240 | `char[80]` |
| `aux_file` | 320 | `char[24]` |
| `qform_code` | 344 | `i32` |
| `sform_code` | 348 | `i32` |
| `quatern_b` | 352 | `f64` |
| `quatern_c` | 360 | `f64` |
| `quatern_d` | 368 | `f64` |
| `qoffset_x` | 376 | `f64` |
| `qoffset_y` | 384 | `f64` |
| `qoffset_z` | 392 | `f64` |
| `srow_x` | 400 | `f64[4]` |
| `srow_y` | 432 | `f64[4]` |
| `srow_z` | 464 | `f64[4]` |
| `slice_code` | 496 | `i32` |
| `xyzt_units` | 500 | `i32` |
| `intent_code` | 504 | `i32` |
| `intent_name` | 508 | `char[16]` |
| `dim_info` | 524 | `u8` |
| `unused_str` | 525 | `char[15]` |
`n = dim[0]` is the number of dimensions. The **sizes** `X`, `Y`, `Z`, `T`,
`C`, `P`, `Q` are `dim[1]` to `dim[7]`, each 1 when its index is more than `n`;
the layout holds `P` and `Q` only at 1 ([§7.1](#71-header)). `v` is `vox_offset` as an integer.

## 3. Data types

| `datatype` | name | Zarr data type | bytes per voxel `b` | samples per voxel |
|---|---|---|---|---|
| 2 | UINT8 | `uint8` | 1 | 1 |
| 4 | INT16 | `int16` | 2 | 1 |
| 8 | INT32 | `int32` | 4 | 1 |
| 16 | FLOAT32 | `float32` | 4 | 1 |
| 64 | FLOAT64 | `float64` | 8 | 1 |
| 256 | INT8 | `int8` | 1 | 1 |
| 512 | UINT16 | `uint16` | 2 | 1 |
| 768 | UINT32 | `uint32` | 4 | 1 |
| 1024 | INT64 | `int64` | 8 | 1 |
| 1280 | UINT64 | `uint64` | 8 | 1 |
| 32 | COMPLEX64 | `complex64` | 8 | 1 |
| 1792 | COMPLEX128 | `complex128` | 16 | 1 |
| 128 | RGB24 | `uint8` | 3 | 3 |
| 2304 | RGBA32 | `uint8` | 4 | 4 |

RGB24 and RGBA32 are the **color** data types: each voxel is its samples
(red, green, blue and, for RGBA32, alpha) in consecutive bytes. COMPLEX64 and
COMPLEX128 are the **complex** data types: a voxel is its real part, then its
imaginary part, each a binary32 or a binary64 in the file's byte order. The file's
voxel data is `X × Y × Z × T × C × P × Q × b` bytes at offset `v`, `x` varying
fastest, then `y`, `z`, `t`, `k`, the index along dimension 5, and the indices along
dimensions 6 and 7.

## 4. The image

The hierarchy is one image at the root ([§10](#10-images)),
without a name, with one array at path `"0"`: the root `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": A}`, where `A` has
`ome` (`M`, below), `zarr_conventions` and `refkv_zarrified` ([§1](#1-declaration)).

### 4.1 The array

**Stored order.** The file holds the voxels as a row-major array `V` whose axes are,
outermost first: `c` (dimension 5) if `n ≥ 5`; `t` if `n ≥ 4`; `z` if `n ≥ 3`; `y`; `x`;
and, for a color type, `c` (the samples). Its sizes are those of the array's axes, and its
elements are `b` bytes, or 1 byte (a sample) for a color type. The axes of `V` are the
array's, in another order when `n ≥ 5` (dimension 5 is stored outside dimension 4) or the
data type is a color type (the samples are stored innermost). `V` is cut as
[§13](#13-source-values-as-arrays) cuts contiguous values, with
the chunk limit `L = 131072` (2^17) bytes, which gives a chunk shape for `V` (1 along its
axes before the cut axis, whole along those after) and the bytes of each chunk.

<a id="type-niftiarray"></a>**`NiftiArray`**, the array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `dimension_names` | array of string | required | the axes: `t` if `n ≥ 4`; `c` if `n ≥ 5` or the data type is a color type; `z` if `n ≥ 3`; then `y` and `x`. (The axes follow `n`, so a dimension of size 1 up to `n` still has its axis.) |
| `shape` | array of integer | required | `T`, `C` (the samples per voxel for a color type), `Z`, `Y` and `X`, each only for the axes present |
| `data_type` | string | required | from [§3](#3-data-types) |
| `chunk_grid` | object | required | regular, its chunk shape `V`'s chunk shape, each axis's size in the array's axis order; of a gzipped file, the array's shape ([§7.4](#74-gzipped-files)) |
| `fill_value` | number or array of number | required | 0, or `[0, 0]` for a complex data type |
| `codecs` | array of object | required | when the axes of `V` are in another order than the array's, `transpose` ([§9](#9-arrays)), with `order` the index in the array's axes of each axis of `V`, in the order of `V` (for example `[1, 0, 2, 3, 4]` for `n ≥ 5`, and `[0, 2, 3, 4, 1]` for a color type with `t`, `c`, `z`, `y` and `x`); then `bytes`, with `"endian"` (`"little"` or `"big"`: the file's byte order) when the data type is larger than 1 byte. There is no compressor but of a gzipped file, whose `bytes` is followed by `refkv.skip` and `gzip` ([§7.4](#74-gzipped-files)) |
| `attributes` | object | required | `{}` |

**Chunks:** every chunk is present. The array's chunk with coords `q_a` along each axis `a`
is the chunk of `V` with the same coords along the same axes: the bytes that
[§13](#13-source-values-as-arrays) gives it, in the order of `V`,
which the transpose codec puts in the array's order. An edge chunk along the cut axis is
followed by zero bytes up to the whole chunk (Zarr stores edge chunks whole).

  For example, a `64 × 64 × 33 × 200` int16 series (`n = 4`) has slices of
  8192 bytes and volumes of 270336, over `L`, so the cut axis is `z`: `k =
  ceil(33 / floor(131072 / 8192)) = 3` chunks of 11 slices each, the chunk
  shape `[1, 11, 64, 64]`. A single voxel's series of 100000 float32
  values is cut along `t` into 4 chunks of 25000.

The array holds the voxels' raw values. NIfTI's value scaling is not
applied; it is recorded in the source metadata ([§5](#5-source-metadata)).

### 4.2 Value scaling

For a data type that is not a color type, the **scaling** applies when
`scl_slope` is finite and not 0; its slope `s` is `scl_slope`, and its
intercept `i` is `scl_inter` if that is finite, else 0. (A color type, or
a `scl_slope` of 0, ±∞ or NaN, has no scaling.) The scaling is
**nontrivial** when `s ≠ 1` or `i ≠ 0`. The scaled value of a voxel is
`s × raw + i`.

### 4.3 Scales, units and position

**Units.** The spatial unit is given by `xyzt_units` modulo 8 (its bits
0–2), and the time unit by `xyzt_units` bitwise-and 56 (its bits 3–5):

| unit | bits | value | OME-NGFF unit |
|---|---|---|---|
| spatial | 0–2 | 1 | `meter` |
| spatial | 0–2 | 2 | `millimeter` |
| spatial | 0–2 | 3 | `micrometer` |
| time | 3–5 | 8 | `second` |
| time | 3–5 | 16 | `millisecond` |
| time | 3–5 | 24 | `microsecond` |

Any other value gives no unit (for time, including Hz, ppm and rad/s). For NIfTI-2 the bits
are those of the `i32` in two's complement.

**Affine.** The image's **affine** is the sform if `sform_code > 0`, else
the qform if `qform_code > 0`, else there is none. (A code of 0 or less is
unset. A set sform is used even when it is not representable; the qform is
then not considered.) OME-NGFF 0.5 places an image only by a scale and a
translation per axis, so an affine is used only when it is
**representable**: an axis-aligned map with a positive diagonal.

- The sform is representable when its 12 values are finite, the six values
  `srow_x[1]`, `srow_x[2]`, `srow_y[0]`, `srow_y[2]`, `srow_z[0]` and
  `srow_z[1]` are 0, and `srow_x[0]`, `srow_y[1]` and `srow_z[2]` are
  positive. Its diagonal is `(srow_x[0], srow_y[1], srow_z[2])` and its
  offset `(srow_x[3], srow_y[3], srow_z[3])`.
- The qform is representable when `quatern_b`, `quatern_c` and `quatern_d`
  are all 0 (the rotation is the identity), `pixdim[0]` is not negative
  (`qfac` is 1; a NaN `pixdim[0]` is not negative), `pixdim[1]`,
  `pixdim[2]` and `pixdim[3]` are finite and positive, and `qoffset_x`,
  `qoffset_y` and `qoffset_z` are finite. Its diagonal is `(pixdim[1],
  pixdim[2], pixdim[3])` and its offset `(qoffset_x, qoffset_y, qoffset_z)`.

An affine that flips or rotates an axis, such as the common radiological
sform with a negative `srow_x[0]`, is not representable: the image then has
no translation, and its scales come from `pixdim`. The affine itself is
always in the source metadata ([§5](#5-source-metadata)).

**Scales.** A number is **valid** if it is finite and positive. Each axis's scale and unit:

| axis | scale | unit |
|---|---|---|
| `x`, `y`, `z` | with a representable affine, the first, second and third values of its diagonal; otherwise `pixdim[1]`, `pixdim[2]` and `pixdim[3]` where valid, and 1 where not | the spatial unit, if any, when the scale is a value of the diagonal or a valid `pixdim`; none for scale 1 from an invalid `pixdim` |
| `t` | `pixdim[4]` if it is valid; else 1 | the time unit with a valid `pixdim[4]`; else none |
| `c` | 1 | none |

**Translation.** With a representable affine, the image has a translation
([§11](#11-units)): the first, second and third values
of its offset for `x`, `y` and `z`, and 0 for `t` and `c` (each only for the
axes present). Otherwise it has none.

### 4.4 Channels

`M` has an `"omero"` member, an [`Omero`](#type-omero), in these two
cases, and in no other. Its `channels` are
[`OmeroChannel`](#type-omerochannel)s:

| case | when | channels | `label` and `color` | `window` |
|---|---|---|---|---|
| **color** | a color data type | one per sample | `("R", "FF0000")`, `("G", "00FF00")`, `("B", "0000FF")` and, for RGBA32, `("A", "FFFFFF")` | `{"min": 0, "max": 255, "start": 0, "end": 255}` |
| **display range** | another data type that is not complex, with `cal_min` and `cal_max` finite, `cal_max > cal_min`, `lo` and `hi` (below) finite, and `C` at most 64 | one per index `k < C` of dimension 5 (one when `n < 5`) | `("C<k>", "FFFFFF")`, `k` in decimal | `{"min": lo, "max": hi, "start": lo, "end": hi}` |

A complex value has no order, so it has no window. The window in raw values is `lo = cal_min` and `hi = cal_max`; when the scaling applies
([§4.2](#42-value-scaling)), `lo` and `hi` are instead the smaller and the larger of
`(cal_min − i) / s` and `(cal_max − i) / s`. One of these is not finite only when the
arithmetic overflows binary64, which only NIfTI-2's binary64 fields can make it do. With
more than 64 channels `M` has no `"omero"` member: the window is the header's `cal_min` and
`cal_max`, and a window per channel would make the root grow with `C`.

## 5. Source metadata

The root's source metadata `S` ([§8](#8-attributes))
is an object with the members of [§5.1](#51-the-root), in that order,
translated by [§12](#12-source-metadata-as-json).
Everything the file holds is in its bytes, which the hierarchy references at
`refkv_source/file`, or, for a pair, its files' under `refkv_source/objects/`
([§14](#14-the-sources-bytes)).

### 5.1 The root

<a id="type-niftiroot"></a>**`NiftiRoot`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `nifti_version` | integer | required | 1 or 2 |
| `byte_order` | string | required | `"little"` or `"big"` |
| `header` | [`NiftiHeader`](#type-niftiheader) | required | every field of the header |
| `scaling` | [`NiftiScaling`](#type-niftiscaling) | optional | present when the scaling is nontrivial ([§4.2](#42-value-scaling)) |
| `affine` | [`NiftiAffine`](#type-niftiaffine) | optional | present when the image has an affine ([§4.3](#43-scales-units-and-position)) |
| `data_file` | string | optional | of a pair, its image file's key ([§7.5](#75-header-and-image-pairs)) |
| `gzip` | [`NiftiGzip`](#type-niftigzip) | optional | present when the file is gzipped whole ([§7.4](#74-gzipped-files)) |

<a id="type-niftiheader"></a>**`NiftiHeader`**: an object with one member per field of
[§2](#2-the-header) for the file's version, in the order of [§2](#2-the-header) and named as
there, whose type is the field's:

| field's type | member's type | value |
|---|---|---|
| `char[k]` | [`Text`](#type-text) | its bytes up to the first NUL, as a text value (for example, `magic` is `"n+1"` or `"n+2"`, the bytes before the first NUL) |
| `i16`, `i32`, `i64`, `u8` | [`Integer`](#type-integer) | the field's value |
| `f32`, `f64` | [`Float`](#type-float) or [`NiftiBits`](#type-niftibits) | the field's value, or its bits when a JSON number or `"NaN"` does not keep them (below) |
| `T[k]` | array of `T`'s type | `k` values |

<a id="type-niftibits"></a>**`NiftiBits`**, a float (`f32` or `f64`) value whose bits a JSON
number or `"NaN"` does not keep:

| member | type | presence | value |
|---|---|---|---|
| `bits` | string | required | `H`, its IEEE 754 bits as 8 (`f32`) or 16 (`f64`) lowercase hexadecimal digits, most significant first, whatever the file's byte order |

These values are a negative zero (bits `80000000` or `8000000000000000`), which some JSON
writers write as `0`, and every NaN but the canonical one (`7fc00000` or
`7ff8000000000000`), which `"NaN"` stands for: one with a payload, a negative one or a
signaling one. (The header's bytes, those after a character field's first NUL included, are
also in the file's bytes, but in a file gzipped whole ([§7.4](#74-gzipped-files)), whose bytes do
not show the header: `NiftiRoot` is all that holds it.)

<a id="type-niftiscaling"></a>**`NiftiScaling`**:

| member | type | presence | value |
|---|---|---|---|
| `slope` | number | required | `s` ([§4.2](#42-value-scaling)) |
| `inter` | number | required | `i` |

<a id="type-niftiaffine"></a>**`NiftiAffine`**:

| member | type | presence | value |
|---|---|---|---|
| `form` | string | required | `"sform"` or `"qform"`: which affine the image has |
| `applied` | boolean | required | whether the affine is representable, and so gives the scales and translation. When it is not, it is still in `header`, and the image is placed by `pixdim` alone: flips and rotations are not applied |

`header` holds every field as stored, including those the layout does not
use, so that a reader who needs, say, the slice timing (`slice_code`,
`slice_duration`), the intent, or the full affine of a rotated image finds
it here. `scaling` is derived from `header`; it is there so that a reader
need not repeat the rules of [§4.2](#42-value-scaling).

## 6. Example

A big-endian NIfTI-1 file at `https://example.org/brain.nii` (the fixture
`formats/nifti/fixtures/nifti_n1_be_int16_4d_scaled.nii`) holds an int16
`4 × 3 × 2 × 5` volume, a radiological sform (not representable, so the
image has no translation), and a slope of 0.5 with an intercept of −20. Its
root `zarr.json` has these attributes (`M` elided):

```json
{
  "ome": M,
  "zarr_conventions": [{
    "uuid": "06e5809d-4d54-4b72-afd0-6bf61a7b4c85",
    "schema_url": "https://d-v-b.github.io/refkv/conventions/nifti/schema.json",
    "spec_url": "https://d-v-b.github.io/refkv/conventions/nifti/",
    "name": "refkv_zarrified",
    "description": "The Zarr layout of a NIfTI source zarrified by refkv, and the source's metadata"
  }],
  "refkv_zarrified": {
    "profile": "nifti",
    "version": 0,
    "source": {"url": "https://example.org/brain.nii", "size": 592},
    "nifti": {
      "nifti_version": 1,
      "byte_order": "big",
      "header": {
        "sizeof_hdr": 348, "data_type": "", "db_name": "", "extents": 0, "session_error": 0, "regular": "", "dim_info": 0,
        "dim": [4, 4, 3, 2, 5, 1, 1, 1],
        "intent_p1": 0.0, "intent_p2": 0.0, "intent_p3": 0.0, "intent_code": 0,
        "datatype": 4, "bitpix": 16, "slice_start": 0,
        "pixdim": [-1.0, 1.5, 1.5, 3.0, 2.5, 1.0, 1.0, 1.0],
        "vox_offset": 352.0, "scl_slope": 0.5, "scl_inter": -20.0,
        "slice_end": 0, "slice_code": 0, "xyzt_units": 10, "cal_max": 10.0, "cal_min": -30.0,
        "slice_duration": 0.0, "toffset": 0.0, "glmax": 0, "glmin": 0,
        "descrip": "", "aux_file": "",
        "qform_code": 0, "sform_code": 1,
        "quatern_b": 0.0, "quatern_c": 0.0, "quatern_d": 0.0,
        "qoffset_x": 0.0, "qoffset_y": 0.0, "qoffset_z": 0.0,
        "srow_x": [-1.5, 0.0, 0.0, 90.0],
        "srow_y": [0.0, 1.5, 0.0, -126.0],
        "srow_z": [0.0, 0.0, 3.0, -72.0],
        "intent_name": "", "magic": "n+1"
      },
      "scaling": {"slope": 0.5, "inter": -20.0},
      "affine": {"form": "sform", "applied": false}
    }
  }
}
```

Its array has the chunk shape `[5, 2, 3, 4]`: its 240 bytes of voxels are
a single chunk.

A `200 × 700` uint8 slice (the fixture `nifti_rowblock_split.nii`) is
140000 bytes, over `L`, so the cut axis is `y`, of rows of 200 bytes: `k =
ceil(700 / floor(131072 / 200)) = 2` chunks of 350 rows, the chunk shape
`[1, 350, 200]`, and its chunk `0/c/0/1/0` holds rows 350 to 699, 70000
bytes.

# Part 2. The profile

The NIfTI profile of [spec/zarrify.md](../../spec/zarrify.md) is [§7](#7-nifti-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 7. NIfTI profile

### 7.1 Header

The input is a NIfTI-1 or NIfTI-2 single file (`.nii`), which its **signature**
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/nifti/profile.json](../../formats/nifti/profile.json)) chose: bytes 0–3 of `H` are the 32-bit integer 348 in either byte order
and bytes 344–347 are `6E 2B 31 00` (`n+1`), NIfTI-1; or bytes 0–3 are the 32-bit integer 540
in either byte order and bytes 4–11 are `6E 2B 32 00 0D 0A 1A 0A` (`n+2`), NIfTI-2. Its header is the first `L` bytes of the file
([the convention §2](#2-the-header)); a file
shorter than `L` bytes is rejected. The file is **little-endian** if bytes
0–3, read as a little-endian 32-bit integer, are `L`, and **big-endian**
otherwise ([§1.2](../../spec/zarrify.md#12-input) has checked that one of the two holds). Every field is read
in that byte order, at the offset and with the type that [the convention §2](#2-the-header)
gives it.

**Checks.** The input is rejected unless all of these hold:

- **Dimensions:** `n = dim[0]` is from 1 to 7, and `dim[i]` is from 1 to
  2^53 − 1 for every `1 ≤ i ≤ n`. The values `dim[i]` for `i > n` are not
  checked.
- **Data type:** `datatype` is in the table of
  [the convention §3](#3-data-types), and
  `bitpix` is 8 times its bytes per voxel `b`.
- **Offset:** `vox_offset` is an integer `v` with `L + 4 ≤ v ≤ 2^53 − 1`.
  For NIfTI-1, `vox_offset` is a binary32 number, which MUST be finite and
  have an integral value. (The voxel data never starts inside the header or
  its 4-byte extender. The NIfTI-1 standard's advice that `vox_offset` be a
  multiple of 16 is not checked, and a `vox_offset` of 0, which some readers
  take to mean 352, is rejected.)
- **Data size:** with `X`, `Y`, `Z`, `T`, `C`, `P`, `Q` the sizes of the convention
  [§2](#2-the-header), the size of the voxel data, `B = X × Y × Z × T × C × P × Q × b`
  computed exactly, is at most 2^53 − 1, and `v + B` is at most the file's size.

**Rejected by the output.** Two rejections are refkv's convention's, of the header the parser
read, for an output of refkv's: if `n ≥ 6`, `dim[6]` MUST be 1, and if `n = 7`, `dim[7]` MUST be
1 (the layout has no axis for dimensions 6 and 7, so CIFTI-2 files, whose data runs along them,
are rejected); and a color data type has `n ≤ 4`. An input that only these reject has
an IR and a description.

Every check applies whatever the other fields hold. No other field is
checked: the values the layout uses ([the convention §4](#4-the-image)) only change the
output as the convention says, and never reject the input. (A display
window whose scaling overflows binary64 is left out, by the convention
[§4.4](#44-channels), rather than rejected by [§1.3](../../spec/zarrify.md#13-arithmetic); no other number the layout computes can
overflow.)

**Extensions.** The 4 extender bytes at offset `L` and, when the first of them is not 0, the
extension **chain** are read. The first extension starts at `q = L + 4`; while `q + 8 ≤ v`, the
extension at `q` has `esize` (`i32`) at `q` and `ecode` (`i32`) at `q + 4`, both in the file's byte
order, and the next starts at `q + esize`. The chain stops, without the extension at `q`, when
`esize < 8` or `q + esize > v`. (The standard's rule that `esize` is a multiple of 16 is not
checked.) The **text ecodes** are 4 (AFNI, XML), 6 (comment), 8 (XCEDE, XML), 32 (CIFTI, XML) and
44 (MRS, JSON). The extensions never reject the input, and never change where the voxel data
starts: it starts at `v` whatever they hold. A gzipped file is read as
[§7.4](#74-gzipped-files) says, and a header-and-image pair as
[§7.5](#75-header-and-image-pairs) says.

### 7.2 Chunks

The voxel data is `B` contiguous bytes at offset `v`, `x` varying fastest:
the voxel with indices `(x, y, z, t, k)` along dimensions 1 to 5 starts at
byte `v + ((((k × T + t) × Z + z) × Y + y) × X + x) × b`. It is the array
`V` of [the convention §4.1](#41-the-array),
row-major at offset `v`.

Every chunk of the convention's array is present. The chunk with coords
`(t, k, z, j, i)` (each only for the axes present), at `0/c/<coords>`, is
the chunk of `V` with those coords along the same axes, and is referenced
as [§13](#13-source-values-as-arrays)
references a chunk of contiguous values (with the chunk limit 2^17 bytes):
one range of source 0, the chunk's bytes in the file, followed for an edge
chunk by its zero padding. Where [§13](#13-source-values-as-arrays) makes that padding a literal
range, it is instead the range `(1, 0, p)` of the output's **zero data
source** ([§1.2](../../spec/zarrify.md#12-input)), `p` the padding's bytes: the
source holds as many zero bytes as the most padding any reference of the
output holds. Where [§13](#13-source-values-as-arrays) copies the chunk (when its reference, with
the padding as a literal range, would not fit in a payload), the chunk is
copied, with its padding. The ranges lie within the file (by the data size
check). The output's source table is source 0, followed by the zero data
source when a reference is padded; it has no other data source.

<a id="type-niftichunk"></a>**`NiftiChunk`**, the chunk of `V` that starts `o` bytes into the
voxel data and holds `l` of its bytes, padded with `p` zero bytes
(by [§13](#13-source-values-as-arrays), for the chunk at
`(i_0, …, i_{a−1}, q, 0, …, 0)`, `o` is the offset it gives the chunk's bytes, `l = m × s_a`
and `p = (c − m) × s_a`, which is 0 but for an edge chunk along the cut axis):

| part | range | presence | value |
|---|---|---|---|
| the voxels | source range `(0, v + o, l)` | required | the chunk's bytes in the file |
| the padding | source range `(1, 0, p)` | optional | when `p > 0`: the first `p` bytes of the zero data source |

Where [§13](#13-source-values-as-arrays) copies the chunk, it is
instead `bytes`: the `l` bytes and the `p` zero bytes.

The archive has no other entries than the root's and the array's `zarr.json`, the
array's chunks, and the references to the source's bytes
([§14](#14-the-sources-bytes)).

### 7.3 Summary

This section is informative. Both implementations print a one-line JSON
summary, with these members:

| member | value |
|---|---|
| `version` | 1 or 2 |
| `byteOrder` | `"little"` or `"big"` |
| `sizes` | each axis's size |
| `dataType` | the array's data type |
| `color` | whether the data type is a color type |
| `chunkShape` | the array's chunk shape, in its axis order |
| `chunks` | the number of the array's chunks |
| `scaling` | `{"slope": s, "inter": i}` when the scaling is nontrivial, else `null` |
| `affine` | `"sform"`, `"qform"` or `null` |
| `translation` | whether the image has a translation |
| `extensions` | whether the extender's first byte is nonzero |
| `dataFile` | of a pair, its image file's key; otherwise absent |
| `gzip` | `true`, when the file is gzipped whole; otherwise absent |

### 7.4 Gzipped files

A file gzipped whole is one gzip member (RFC 1952) that holds a NIfTI file, as `gzip` and dcm2niix
write `.nii.gz`. This profile reads it ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input),
**Choosing the profile**: the signature of [§7.1](#71-header) holds of what the file's first bytes
inflate to). **`S`** is the stream, those bytes the member holds. Every check of [§7.1](#71-header)
is made of `S` as of a file, but that nothing bounds `v + B` but the trailer's check below, and
a file is too short when `S` is. A stream that holds a pair's header file ([§7.5](#75-header-and-image-pairs))
matches no signature, and is rejected by [spec/zarrify.md §1.2](../../spec/zarrify.md#12-input).

**Reads.** The file's first bytes, doubling from 64 KiB until they inflate to as much of `S` as is
wanted, and the last 4 bytes of the file, its trailer's `ISIZE`. What is wanted is the first 552
bytes of `S`, and when the extender's first byte is not 0, the extension chain, from `L + 4` to
where it ends ([§7.1](#71-header)) or `v`: 1 MiB of it first, then twice as much as is read, until
the bytes read hold its end and, before `v`, the 8 bytes after it, which show it ends there. Both are budgets, limits a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): the file's first bytes are at most
16 MiB (2^24), `nifti.gzip_window`, and the chain at most 1 MiB (2^20), `nifti.gzip_chain`. Past
either the input is refused, naming it: `budget: the gzip stream's first <n> bytes are not within
the file's first <limit> bytes (limit "nifti.gzip_window")`, `budget: the extension chain of the gzip
stream takes more than <limit> bytes (limit "nifti.gzip_chain")`, the latter when the bytes read hold
more than the limit of the chain's extensions (not of the 8 bytes after them): an extension whose
`esize` reaches past the bytes read asks for more of them. A stream that ends before what is wanted
is read to where it ends. No other byte is inflated.

**The trailer.** The input is rejected when `S` ends before `L + 4` bytes (`the gzip stream ends or
breaks in the header's first <L + 4> bytes`), or when `ISIZE`, the stream's size modulo 2^32, is not
`(v + B) mod 2^32`: `the gzip trailer records a stream of <ISIZE> bytes modulo 2^32, not the <v + B>
of the header and the voxel data: bytes after the voxel data, or a file of several gzip members,
which a chunk cannot decode`. A `bytes` codec refuses a chunk of another length than the array's,
and several members are what `bgzip` writes: its last trailer records its last block's size.

**The array** is `V` as [§4.1](#41-the-array) says, in **one chunk of the whole array**: its chunk
shape is the array's shape, and its codecs are those of [§4.1](#41-the-array), then:

| codec | when |
|---|---|
| `{"name": "refkv.skip", "configuration": {"length": v}}` | always: `v` is at least `L + 4`. It passes over the header, the extender and the extensions |
| `{"name": "gzip", "configuration": {"level": 6}}` | always: its level, which decoding ignores, is written as refkv writes its own gzip chunks' |

<a id="type-niftigzipchunk"></a>**`NiftiGzipChunk`**, the array's one chunk, `0/c/0/.../0`:

| part | range | presence | value |
|---|---|---|---|
| the stream | source range `(0, 0, size)` | required | the whole file, which the `gzip` codec decodes |

<a id="type-niftigzip"></a>**`NiftiGzip`**, what the file's bytes do not show of what the header
is followed by:

| member | type | presence | value |
|---|---|---|---|
| `skip` | integer | required | `v` |
| `extender` | array of integer | required | the 4 extender bytes |
| `extensions` | array of [`NiftiGzipExtension`](#type-niftigzipextension) | required | the extensions of the chain ([§7.1](#71-header)) in the bytes of `S` read, in chain order |

<a id="type-niftigzipextension"></a>**`NiftiGzipExtension`**:

| member | type | presence | value |
|---|---|---|---|
| `esize` | integer | required | its `esize` |
| `ecode` | integer | required | its `ecode` |
| `data` | [`Text`](#type-text) | optional | its data up to the first NUL, for a text ecode ([§7.1](#71-header)) of an extension of at most 1024 bytes |

**The cost is reads.** Nothing is copied and every value is exact, but the chunk is coarse: a
gzip stream has no index, so a reader inflates the whole stream to read any value, even one slice,
holds the whole array in memory to do so, and reads it with no concurrency. Zarrifying stays cheap,
since only the start of the stream is inflated. A reader that needs random access to a large
volume should decompress the file once and zarrify that, which gives chunks of at most 128 KiB.

### 7.5 Header-and-image pairs

A NIfTI file may be two files: a **header file** `.hdr`, whose header has the magic `ni1` or `ni2`, and
an **image file** `.img` beside it, which holds the voxels. The input is the header file. An `.img` file has no
signature, so it cannot be named. A file with the magic `n+1` or `n+2` is a single file whatever
its name.

**Signature.** This profile's signature ([§7.1](#71-header)) also holds of a file with bytes 0–3 the
32-bit integer 348 in either byte order and bytes 344–347 `6E 69 31 00` (`ni1`), NIfTI-1; or bytes 0–3
the integer 540 and bytes 4–11 `6E 69 32 00 0D 0A 1A 0A` (`ni2`), NIfTI-2. A header without either
magic, such as ANALYZE 7.5's, matches no signature and is rejected.

**Siblings** ([spec/zarrify.md §1.9](../../spec/zarrify.md#19-sources-beside-the-input)):

| what | it says |
|---|---|
| form | on demand: a file with the pair's magic is a file read as a store, any other is a file input |
| names | one derived key: the header file's key with its last four characters `.hdr` as `.img`, or `.HDR` as `.IMG`. A key that does not end in one of them is rejected: `the header file "<key>" of a NIfTI pair is not named .hdr, which is how its image file's name is found` |
| probes | one batch, of the one key; required: `the image file "<key>" does not exist` |
| identity | the format records nothing that says which files belong together. So the profile checks what it can: that the voxel data lies within the image file |
| order | first use: the image file is source 0, and the zero data source, when a reference is padded, source 1 |
| reads | the header file's first 552 bytes, then the whole of it when it is longer, of at most 2^24 bytes, the budget `nifti.max_header`, which a caller raises ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)) (`budget: the header file "<key>" of <size> bytes is more than 16777216, which the profile reads whole (limit "nifti.max_header")`, the limit's value in place of 16777216), and the image file only for the edge chunks [§7.2](#72-chunks) copies |

**The checks** are those of [§7.1](#71-header), of the header file, with two differences. `v`, the voxel
offset, is a position in the image file, so it is an integer from 0 to 2^53 − 1, and is usually 0. `v
+ B` is at most the image file's size. The header file may end at its header, with no extender;
when it has one, the chain ([§7.1](#71-header)) lies in the header file, whose size takes the place of `v`.

**The array and its chunks** are the single file's ([§4.1](#41-the-array), [`NiftiChunk`](#type-niftichunk)), source 0
being the image file. The root's `source.url` is the header file's object URL
([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)), and its `data_file` the image file's key.

### 7.6 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the input: what it found of the file's known structures,
in NIfTI's own terms, for a projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). Its JSON Schema is
[nifti/description.json](description.json). It holds none of an output's decisions: the data
type of a datatype code ([§3](#3-data-types)), the axes and their order, the scaling, the scales,
units, affine and position ([§4](#4-the-image)), the chunks ([§7.2](#72-chunks)) and the root's
source metadata ([§5](#5-source-metadata)) are the projection's.

It is a JSON object with these members:

| member | value |
|---|---|
| `version` | `1` or `2`, as the signature selects it ([§7.1](#71-header)) |
| `byte_order` | `little` or `big`: the order in which the header's first field is its length |
| `header` | every field of the header of the version, as the root's `header` gives it ([§5.1](#51-the-root)) |
| `extender` | the 4 bytes after the header, as integers; null for a pair's header file that ends at its header ([§7.5](#75-header-and-image-pairs)) |
| `voxels` | the voxel data's range: `offset`, `v`, and `bytes`, its size `B` ([§7.1](#71-header)); of a gzipped file ([§7.4](#74-gzipped-files)), in the stream; of a pair, in the image file |
| `gzip` | of a gzipped file only: `skip`, `v`; `head`, the header's bytes in the stream, as lowercase hexadecimal; and `extensions`, each extension of the chain the stream's start holds, its `esize` and `ecode`, and the `data` of a text code's of at most 1024 bytes as a text value ([§12](#12-source-metadata-as-json)) |
| `elements` | the ids of its IR elements ([formats/nifti/source-model.md](source-model.md)) by name: `voxels`, and of a file that is not gzipped, `header`, `extender` (when there is one) and `extensions`, the chain's in its order |
| `header_key`, `data_key` | of a pair only: the header file's and the image file's keys |
| `ignored` | read from a listed store, the keys the listing ignored ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)), in ascending order of their UTF-8 bytes; absent when there are none |

The voxels' stored description is keyed by `header`, or of a gzipped file by `voxels`, the stream
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). The projection reads the header
from the IR's `header` value, or a gzipped file's from `gzip.head`, and makes every decision of
[§3](#3-data-types), [§4](#4-the-image), [§5](#5-source-metadata) and [§7.2](#72-chunks) from it. A
pair's store run also reads the edge chunks the projection copies ([§7.5](#75-header-and-image-pairs)),
once the parser is done, and gives them to the projection apart from the description.

The parser still makes one decision of the output: the `voxels` element's form names the data type
of [§3](#3-data-types) ([formats/nifti/source-model.md](source-model.md)).

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 8. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's NIfTI profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in this
convention, a pair's `refkv_source`, when it has source metadata ([§14](#14-the-sources-bytes)). A
node that declares it has, in its attributes, the members of a
<a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the CMO of [§1](#1-declaration) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on any other node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "nifti", "version": N, "source": {"url": "<U>"}, "nifti": S}
```

and on any other node `{"nifti": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§5](#5-source-metadata) specifies: what the source's
header holds for that node, translated by [§12](#12-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"nifti"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"nifti"` | object | optional | `S`, the root's source metadata, a [`NiftiRoot`](#type-niftiroot); present only when `S` has at least one member |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"nifti"` | object | required | `S`, the node's source metadata, which has at least one member |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the source: of the file for a file input, and of the header file for a pair, a file read as a store ([§7.5](#75-header-and-image-pairs)) |
| `size` | integer | optional | `Z`, the file's size in bytes, after `url`: present for a file input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and for no file read as a store ([§14](#14-the-sources-bytes)) |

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
source metadata (a pair's `empty` keys, [§14](#14-the-sources-bytes)). The references to the
source's bytes are under it too, as keys that are not nodes ([§14](#14-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§10](#10-images)) | the image, the root |
| `zarr_conventions` | [`Declaration`](#type-declaration) | nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 9. Arrays

The array's `zarr.json` is the JSON object below, but that its fill value is `[0, 0]` for a complex
data type ([§4.1](#41-the-array)). The object:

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
| `data_type` | string | required | a Zarr v3 data type, which [§3](#3-data-types) gives |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or array of number | required | `0`, or `[0, 0]` for a complex data type |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json` (the image's is an
[`ImageGroup`](#type-imagegroup), [§10](#10-images)):

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `{}`, or a [`Declaration`](#type-declaration) when the group declares the convention ([§8](#8-attributes)) |

This document names its array's type, [`NiftiArray`](#type-niftiarray), after this one, by the
members it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape, `fill_value`, `codecs`,
`dimension_names` and `attributes`); the members it does not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that order: `t` (time), `c`
(channel), `z`, `y`, `x` (space). `y` and `x` are always present; [§4.1](#41-the-array) says when
the others are.

**Codecs.** `codecs` is built from these, in the order of their step: at most one codec of each
step, and always one of step 3.

| step | codec | when |
|---|---|---|
| 1 | `{"name": "transpose", "configuration": {"order": [...]}}` | the axes of `V`, the voxels' stored order, are in another order than the array's ([§4.1](#41-the-array)). `order` lists the index in the array's axes of each axis of `V`, in the order of `V` |
| 3 | `{"name": "bytes"}` (no `configuration`) | a 1-byte data type |
| 3 | `{"name": "bytes", "configuration": {"endian": "little"}}`, or `"big"` | a larger data type, by the file's byte order |
| 4 | `{"name": "refkv.skip", "configuration": {"length": v}}` | a file gzipped whole ([§7.4](#74-gzipped-files)): the stream's first `v` bytes, the header, the extender and the extensions, are passed over |
| 5 | `{"name": "gzip", "configuration": {"level": 6}}` | a file gzipped whole ([§7.4](#74-gzipped-files)): the bytes are one gzip member (RFC 1952) |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own, or refkv's own, which are named `refkv.<codec>`. This table lists them,
one row per codec, by name:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `gzip` | zarr-python | zarr-python |  |
| `refkv.skip` | refkv | refkv | [npy §4.4](../npy/spec.md#44-the-refkvskip-codec) |
| `transpose` | zarr-python | zarr-python |  |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says: no codec of the others drops the header, extender and extensions that a gzipped file's
stream inflates to before its voxels. refkv's Python package provides its own codecs to
zarr-python through the `zarr.codecs` entry points.

## 10. Images

The image is a group whose `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M}}`, where `M` is the OME-NGFF 0.5
object below. The image's other attributes are those of [§8](#8-attributes) (the convention's
declaration and property), and no other member is allowed. `M` is:

```json
{
  "version": "0.5",
  "multiscales": [{
    "axes": [{"name": "t", "type": "time", "unit": "second"}, ...],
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
| `attributes` | object | required | `ome`, an [`OmeImage`](#type-omeimage), and the members of a [`Declaration`](#type-declaration): the image is the root, which declares the convention |

<a id="type-omeimage"></a>**`OmeImage`**, `M`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`Multiscale`](#type-multiscale) | required | one multiscale |
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`, only where [§4.4](#44-channels) says so |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's array, in its order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | the one level |

The image has no name ([§4](#4-the-image)), so `Multiscale` has no `name`.

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"t"`, `"c"`, `"z"`, `"y"` or `"x"` (**Axes**, [§9](#9-arrays)) |
| `type` | string | required | `"time"` for `t`, `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | an OME-NGFF unit ([§11](#11-units)), only when [§4.3](#43-scales-units-and-position) gives one |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"` |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), followed by a [`Translation`](#type-translation) only where [§4.3](#43-scales-units-and-position) gives one (**Translation**) |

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
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per channel, as [§4.4](#44-channels) gives them |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present when the convention gives the channel a window: in this convention, always ([§4.4](#44-channels)) |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

## 11. Units

An axis's unit is an OME-NGFF unit, which [§4.3](#43-scales-units-and-position) gives from
`xyzt_units`: `meter`, `millimeter`, `micrometer`, `second`, `millisecond` or `microsecond`. Any
other value gives no unit (the scale is still used).

**Translations.** Where the convention places the image in space
([§4.3](#43-scales-units-and-position), **Translation**), the translation applies to every level,
and is 0 for every axis it does not name.

## 12. Source metadata as JSON

[§5](#5-source-metadata) lists, for each node, the source's fields and how each becomes a member of
`S`. Unless it says otherwise:

- **Names.** A field's member is named as NIfTI's own specification (`nifti1.h`, `nifti2.h`) names
  the field, and members appear in the order the section lists them. A field the source does not
  have is absent (not `null`). The order of an object's members is not significant: producers
  compare JSON values ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)), and a
  JavaScript producer cannot keep integer-like names in place.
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
exactly. Where the convention reads an integer from decimal text, it reads it within the range
NIfTI declares for the value, or, where NIfTI declares none, within a range the convention sets and
says: an integer outside that range is no value of the format, and the convention reads it as it
reads text that is not a number. An integer of the source's binary fields is within its field's
width.

These rules apply to values the convention translates from the source's bytes; it copies no JSON
document of the source.

## 13. Source values as arrays

This convention keeps no source value as an array of `refkv_source`, but its image's array is the
voxels `V` cut as contiguous values are ([§4.1](#41-the-array)), with the chunk limit `L` = 131072
(2^17) bytes, but that the array of a gzipped file is one chunk, the array's shape
([§7.4](#74-gzipped-files)):

- <a id="type-contiguous"></a>**Contiguous values** (an array of shape `S`, of rank `r`, whose
  elements of `e` bytes the source holds contiguously in row-major order) are cut so that no chunk
  holds more than `L` bytes and none lies outside the array. With `s_j = e × S[j+1] × … × S[r−1]`,
  the bytes of one index along axis `j`, an axis `j` with `s_j ≤ L` and `n = S[j]` is cut into
  `k = ceil(n / floor(L / s_j))` chunks, or rather, among the counts `q = k`, …, `min(2k, n)` (each
  with chunks of `c = ceil(n / q)` indices and the edge padding `(ceil(n / c) × c − n) × s_j`
  bytes), the first whose padding is at most 1024 bytes, or, if none is, the one with the least
  padding (the first of equals), when that padding is at most 64512 bytes (2^16 − 2^10) and, times
  the number of edge chunks (`S[0] × … × S[j−1]`), at most 2^20 bytes or 1/64 of the array's bytes
  (`floor(e × S[0] × … × S[r−1] / 64)`), whichever is larger. The cut axis `a` is the first `j`
  with `s_j ≤ L` (`e` is at most `L`) that some such count fits, or the last axis, with `k` chunks,
  if none does. The chunk shape is 1 along the axes before `a`, `c` along `a` and `S[j]` along
  those after, and the grid has `ceil(n / c)` chunks along `a`. The chunk at
  `(i_0, …, i_{a−1}, q, 0, …, 0)` is the `m × s_a` bytes, `m = min(c, n − q × c)`, that start
  `((… (i_0 × S[1] + i_1) × … ) × S[a−1] + i_{a−1}) × n × s_a + q × c × s_a` bytes into the values;
  when `m < c` it is padded with `(c − m) × s_a` zero bytes, a literal of the reference when the
  reference fits in a payload ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and otherwise the
  chunk is copied with its padding. (A profile may name that literal's bytes as a range of its zero
  data source instead, as [spec/zarrify.md §1.2](../../spec/zarrify.md#12-input) allows: the chunk is
  copied all the same when the reference, with the literal, would not fit.) An array of rank 0 is
  one chunk; an array with a size of 0 has no chunks, and the chunk shape `max(1, S[j])`.

What each chunk holds is these bytes. A producer references them in the source where it can, and
copies them where it must.

## 14. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by NIfTI's own
specification. Which entries hold them depends on the input
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§1.8](../../spec/zarrify.md#18-files-read-as-stores)):

- **A file**, a single file gzipped or not. The entry `refkv_source/file` is a reference whose
  single range is `(0, 0, Z)`, the whole file, `Z` its size, and the root's
  [`Source`](#type-source) has the member `size`, `Z`. There is no such entry when `Z` is 0.
- **A file read as a store**, a header-and-image pair
  ([spec/zarrify.md §1.8](../../spec/zarrify.md#18-files-read-as-stores),
  [§7.5](#75-header-and-image-pairs)), whose objects are then the header file and the image file.
  Every object whose size `s` is not 0, and that no other entry of the hierarchy references whole
  (by a range of that object from 0, of `s` bytes, as a chunk of the whole image file does), is the
  entry `refkv_source/objects/<k>`, `k` its key escaped (below), a reference whose single range is
  the whole object. The keys of the objects of size 0 are the member `empty` of `refkv_source`'s
  source metadata ([§8](#8-attributes)), in ascending order of their UTF-8 bytes, present only when
  it is not empty. So every object is referenced whole, in one range, by an entry, or named in
  `empty`.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node ([§8](#8-attributes)), present when it has source metadata: its `empty` member, when present |
| `refkv_source/file` | object | the reference `(0, 0, Z)` | a file's bytes, whole; present when `Z` is not 0 |
| `refkv_source/objects/<k>` | object | the reference `(i, 0, s)`, `i` the object's source | an object of a pair that no other entry references whole, and whose size `s` is not 0 |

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
