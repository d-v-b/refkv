# DICOM

The Zarr layout of a DICOM Part 10 file (PS3.10) with native, or JPEG,
lossless JPEG, JPEG-LS, RLE, JPEG 2000 or HTJ2K encapsulated pixel data, including whole-slide images, and the
translation of its File Meta Information and dataset into the DICOM JSON
Model. The rules every refkv convention may follow that this one follows are stated for it in
[Part 3](#part-3-the-conventions-general-rules). How
refkv produces this layout as a reference store is the DICOM profile,
[Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `acf17198-e5a5-48d3-8187-22ec4bb40ea5` ·
Schema: [schema.json](schema.json)

Changes: [changes/dicom/](changes/), one file per change.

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
   that is large, or that grows with the data, is on the source metadata node ([§10](#10-attributes)), which a reader only opens when it wants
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
| `zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | `M`: no `name`, one level, the array `0`, with the scales of [§4](#4-output) and no translation, and `omero`, whose channels are [`DicomChannel`](#type-dicomchannel)s |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"dicom"`, `version` the convention's version, `source.url` the file's URL, `source.size` its size (the store form's: the store's URL alone, [§9.3](#93-source-metadata)) |
| `zarr.json#/attributes/refkv_zarrified/dicom` | attribute | [`DicomRoot`](#type-dicomroot) | the root's source metadata ([§5.1](#51-the-root)) |
| `0/zarr.json` | array | [`DicomArray`](#type-dicomarray) | the pixels ([§4](#4-output)) |
| `palette/zarr.json` | array | [`DicomPalette`](#type-dicompalette) | the lookup tables of a `PALETTE COLOR` image ([§4.1](#41-the-palette)) |
| `palette/c/<k>/0` | chunk | a source range | table `k`, red, green or blue ([§4.1](#41-the-palette)) |
| `0/c/<coords>` | chunk | [`DicomChunk`](#type-dicomchunk) | a frame, or one sample of it when planar, or for 1-bit frames that do not all start on a byte the whole data; every chunk is present ([§4](#4-output), [§7.6](#76-chunk-references)) |
| `refkv_source/file` | object | [the reference `(0, 0, Z)`](#table-source) | the file's bytes, whole, `Z` its size; present when `Z` is not 0 ([§14](#14-the-sources-bytes)); the `BulkDataURI`s and the root's `pixel_extra` and `trailing` name ranges of it ([§5.2](#52-the-datasets-as-json), **Bulk data URIs**) |
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the store form's ([§9.3](#93-source-metadata)), when the store has an empty object or an ignored key: its source metadata `{"empty": E, "ignored": I}`, each member only when it is not empty |
| `refkv_source/objects/<k>` | object | [the reference `(i, 0, s)`](#table-source) | the store form's: each object of the store that no instance references and whose size is not 0, at its key `<k>` escaped ([§14](#14-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<coords>` | the chunk's coordinates along the array's axes, in decimal, one key segment each: `<c>/<f>/<row>/<column>`, each of `<c>` and `<f>` only for the axes present (so it stands for two to four segments), as [§4](#4-output) gives them |
| `<k>` | an object's key of the store form, its last segment escaped ([§14](#14-the-sources-bytes)); it stands for one or more segments |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with the source
metadata of [§5](#5-source-metadata) as the member `"dicom"`; `refkv_source` has no source metadata but in the store form ([§9.3](#93-source-metadata)). Its CMO is:

```json
{
  "uuid": "acf17198-e5a5-48d3-8187-22ec4bb40ea5",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/dicom/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/dicom/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a DICOM source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO, with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"acf17198-e5a5-48d3-8187-22ec4bb40ea5"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/dicom/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-dicom-v<N>/formats/dicom/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/dicom/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-dicom-v<N>/formats/dicom/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a DICOM source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, and what the URLs of each name, are those of
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**.

The image's array has no attributes.

## 2. The source

The input is one DICOM Part 10 file (PS3.10): a 128-byte preamble, `DICM`,
the File Meta Information, then a dataset whose last element read is Pixel
Data. One file is one image with one pyramid level; a whole-slide image's
other levels are other files, which the store form joins ([§9](#9-the-store-form)).


### 2.1 Transfer syntax

The File Meta Information is the file's group `0002` elements, from offset
132; the top-level dataset follows it and runs until Pixel Data
`(7FE0,0010)`. ([§7.2](#72-file)
says how they are read.)

- **Transfer syntax:** the meta element `(0002,0010)` (Transfer Syntax UID)
  is required, and its VR MUST be `UI`. Its value, a string ([§2.2](#22-attributes)), selects
  the dataset's encoding and the pixel data's form, and MUST be one of:

  | UID | name | encoding | pixel data |
  |---|---|---|---|
  | `1.2.840.10008.1.2` | Implicit VR Little Endian | implicit, little | native |
  | `1.2.840.10008.1.2.1` | Explicit VR Little Endian | explicit, little | native |
  | `1.2.840.10008.1.2.2` | Explicit VR Big Endian (retired) | explicit, big | native |
  | `1.2.840.10008.1.2.5` | RLE Lossless | explicit, little | encapsulated, `dicomrle` |
  | `1.2.840.10008.1.2.4.50` | JPEG Baseline (Process 1) | explicit, little | encapsulated, `jpeg` |
  | `1.2.840.10008.1.2.4.57` | JPEG Lossless, Non-Hierarchical (Process 14) | explicit, little | encapsulated, `ljpeg` |
  | `1.2.840.10008.1.2.4.70` | JPEG Lossless, Non-Hierarchical, First-Order Prediction (Process 14, Selection Value 1) | explicit, little | encapsulated, `ljpeg` |
  | `1.2.840.10008.1.2.4.80` | JPEG-LS Lossless | explicit, little | encapsulated, `jpegls` |
  | `1.2.840.10008.1.2.4.81` | JPEG-LS Near-Lossless | explicit, little | encapsulated, `jpegls` |
  | `1.2.840.10008.1.2.4.90` | JPEG 2000 (lossless only) | explicit, little | encapsulated, `jpeg2k` |
  | `1.2.840.10008.1.2.4.91` | JPEG 2000 | explicit, little | encapsulated, `jpeg2k` |
  | `1.2.840.10008.1.2.4.201` | HTJ2K (lossless only) | explicit, little | encapsulated, `htj2k` |
  | `1.2.840.10008.1.2.4.202` | HTJ2K with RPCL (lossless only) | explicit, little | encapsulated, `htj2k` |
  | `1.2.840.10008.1.2.4.203` | HTJ2K | explicit, little | encapsulated, `htj2k` |

  Any other value, including Deflated Explicit VR Little Endian and the other JPEG processes (among them
  the lossy extended and hierarchical ones), rejects the input:
  their frames are not a single stream that a codec of [§11](#11-arrays) decodes.

### 2.2 Attributes

The attributes read are these. Those marked **(FG)** are read from two
places: the first item of `(0028,9110)` (Pixel Measures Sequence) in the
first item of `(5200,9229)` (Shared Functional Groups Sequence) of the
top-level dataset, and the top-level dataset itself. All others are read
only from the top-level dataset. An element with length 0 counts as absent.
Attributes elsewhere (in other items, or deeper) are not read.

| tag | name | VR | kind |
|---|---|---|---|
| `(0008,0016)` | SOP Class UID | UI | string |
| `(0018,0088)` | Spacing Between Slices (FG) | DS | decimals |
| `(0018,1063)` | Frame Time | DS | decimals |
| `(0028,0009)` | Frame Increment Pointer | AT | tag |
| `(0020,9311)` | Dimension Organization Type | CS | string |
| `(0028,0002)` | Samples per Pixel | US | integer |
| `(0028,0004)` | Photometric Interpretation | CS | string |
| `(0028,0006)` | Planar Configuration | US | integer |
| `(0028,0008)` | Number of Frames | IS | integer string |
| `(0028,0010)`, `(0028,0011)` | Rows, Columns | US | integer |
| `(0028,0030)` | Pixel Spacing (FG) | DS | decimals |
| `(0028,0100)` | Bits Allocated | US | integer |
| `(0028,0101)` | Bits Stored | US | integer |
| `(0028,0102)` | High Bit | US | integer |
| `(0028,0103)` | Pixel Representation | US | integer |
| `(0028,1050)`, `(0028,1051)` | Window Center, Window Width | DS | decimals |
| `(0028,1101)`, `(0028,1102)`, `(0028,1103)` | Red, Green, Blue Palette Color Lookup Table Descriptor | US or SS | [§4.1](#41-the-palette) |
| `(0028,1201)`, `(0028,1202)`, `(0028,1203)` | Red, Green, Blue Palette Color Lookup Table Data | OW or OB | [§4.1](#41-the-palette) |
| `(0028,1221)`, `(0028,1222)`, `(0028,1223)` | Segmented Red, Green, Blue Palette Color Lookup Table Data | any | whether it is present ([§4.1](#41-the-palette)) |
| `(0028,1052)`, `(0028,1053)` | Rescale Intercept, Rescale Slope | DS | decimals |
| `(0048,0006)`, `(0048,0007)` | Total Pixel Matrix Columns, Rows | UL | integer |
| `(0048,0302)` | Number of Optical Paths | UL | integer |
| `(0048,0303)` | Total Pixel Matrix Focal Planes | UL | integer |
| `(7FE0,0001)` | Extended Offset Table | OV | 64-bit integers |
| `(7FE0,0002)` | Extended Offset Table Lengths | OV | 64-bit integers |
| `(7FE0,0010)` | Pixel Data | OB or OW | [§7.5](#75-frames) |

Every attribute of the table present where it is read is checked as below,
whether or not its value ends up in the output.

- **VR:** in explicit VR, the element's VR MUST be the table's, else the
  input is rejected. (In implicit VR there is none to check.)
- **Length:** an attribute of the table other than Pixel Data MUST NOT have
  an undefined length (in implicit VR, [§7.3](#73-datasets-and-sequences) walks such an element as a
  sequence; it is then rejected here).
- **Kind:** the value is read by the table's kind:

  | kind | value |
  |---|---|
  | tag | `u16` group and `u16` element pairs in the dataset's byte order; its length MUST be a multiple of 4, and the first pair is used, as the tag `(group,element)` |
  | integer | `u16` (US) or `u32` (UL) values in the dataset's byte order; its length MUST be a multiple of 2 (4), and the first value is used |
  | 64-bit integers | `u64` values in the dataset's byte order; the length MUST be a multiple of 8, and every value MUST be at most 2^53 − 1 |
  | string | the value's bytes, split at each backslash (byte `5C`) into string values, each with its leading and trailing bytes `20` (space) and `00` removed. The first is used, as bytes (compared byte for byte with the ASCII text given here) |
  | integer string | the first string value MUST be one or more digits ([spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic)), optionally preceded by `+` or `-`, and is read as a decimal integer, which for Number of Frames MUST be from 1 to 2^53 − 1. Otherwise the input is rejected |
  | decimals | the string values. A value is **valid** if it matches `[+-]?([0-9]+(\.[0-9]*)?\|\.[0-9]+)([eE][+-]?[0-9]+)?` and its binary64 value ([spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic)) is finite. Invalid values never reject the input; they make the attribute unusable where [§4](#4-output) says so |

An **(FG)** attribute is taken from the Pixel Measures item if it is present
there, else from the top-level dataset. (The choice is made by presence: an
unusable value in the item does not fall back to the top level.)

## 3. The image

- **Rows**, **Columns**, **Samples per Pixel**, **Photometric
  Interpretation**, **Bits Allocated**, **Bits Stored** and **Pixel
  Representation** are required. Rows and Columns MUST be at least 1.
- **Samples per Pixel** `S` MUST be 1 or 3. Planar Configuration is required
  when `S` is 3, and MUST then be 0 (interleaved) or 1 (planar); when `S` is
  1 it is not used (but is checked as [§2.2](#22-attributes) says).
- **Number of Frames** `N` defaults to 1.
- **Bits:** Bits Stored MUST be from 1 to Bits Allocated. High Bit, when
  present, MUST be Bits Stored − 1. Pixel Representation MUST be 0
  (unsigned) or 1 (signed).
- **Data type:** `uint` (Pixel Representation 0) or `int` (1), then Bits
  Allocated; `bool` for Bits Allocated 1. Bits Allocated MUST be 1, 8, 16 or 32 for native pixel data, 8
  for `jpeg`, 8, 16 or 32 for `dicomrle`, and 8 or 16 for `ljpeg`, `jpegls`, `jpeg2k` and `htj2k`. For `jpeg`, Bits Stored MUST be 8 and
  Pixel Representation 0. For Bits Allocated 1, `S` MUST be 1, Bits Stored 1 and Pixel
  Representation 0, and the file MUST NOT be a whole-slide image. (For `ljpeg`, each frame's precision is checked
  against Bits Allocated and Pixel Representation, as is `jpegls`'s, [§7.5](#75-frames).)
- **Packed bits:** native pixels of Bits Allocated 1 are one run of bits, which frames follow
  each other in without padding: pixel `i` of the run is bit `i mod 8`, from the least
  significant, of byte `⌊i / 8⌋` (PS3.5
  [8.1.1](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_8.html#sect_8.1.1)).
- **Cells:** native pixels of more bits are read as whole cells of Bits Allocated bits.
  When Bits Stored is less, the cells are not masked or sign-extended: the
  output equals the stored values only when the unused high bits are 0
  (unsigned) or copies of the sign bit (signed), as writers produce them.
- **Photometric Interpretation** (a string) and `S` MUST be one of:

  | pixel data | `S` = 1 | `S` = 3 |
  |---|---|---|
  | native | `MONOCHROME1`, `MONOCHROME2`, `PALETTE COLOR` | `RGB`, `YBR_FULL` |
  | `dicomrle` | `MONOCHROME1`, `MONOCHROME2`, `PALETTE COLOR` | `RGB`, `YBR_FULL` |
  | `jpeg` | `MONOCHROME1`, `MONOCHROME2` | `RGB`, `YBR_FULL`, `YBR_FULL_422` |
  | `ljpeg` | `MONOCHROME1`, `MONOCHROME2`, `PALETTE COLOR` | `RGB` |
  | `jpegls` | `MONOCHROME1`, `MONOCHROME2`, `PALETTE COLOR` | `RGB`, `YBR_FULL` |
  | `jpeg2k` | `MONOCHROME1`, `MONOCHROME2`, `PALETTE COLOR` | `RGB`, `YBR_FULL_422`, `YBR_ICT`, `YBR_RCT` |
  | `htj2k` | `MONOCHROME1`, `MONOCHROME2`, `PALETTE COLOR` | `RGB`, `YBR_ICT`, `YBR_RCT` |

  Anything else is rejected: subsampled native or RLE `YBR_*`, and the combinations a JPEG or
  JPEG 2000 decoder does not turn into RGB, among them every one of lossless JPEG but `RGB`
  (a lossless JPEG decoder applies no color transform). Three samples decode to RGB, but for
  `YBR_FULL` of native, `dicomrle` and `jpegls` pixel data, whose samples are Y, Cb and Cr as
  stored: no codec of [§11](#11-arrays) converts them, and an image
  keeps its stored values. `PALETTE COLOR` samples are indices, with the lookup tables as an array
  of their own ([§4.1](#41-the-palette)).

**Whole-slide images.** The file is a **whole-slide image** if its SOP Class
UID is `1.2.840.10008.5.1.4.1.1.77.1.6` (VL Whole Slide Microscopy Image
Storage). Then:

- Dimension Organization Type MUST be `TILED_FULL` (`TILED_SPARSE`, whose
  frames are placed by per-frame positions, and an absent value are
  rejected);
- Total Pixel Matrix Columns `W` and Rows `H` are required and MUST be at
  least 1;
- Number of Optical Paths and Total Pixel Matrix Focal Planes default to 1
  and MUST be 1;
- the frames are tiles of `Rows × Columns` in row-major order: with
  `TC = ceil(W / Columns)` and `TR = ceil(H / Rows)`, `N` MUST equal
  `TR × TC`, and frame `f` is tile row `f div TC`, column `f mod TC`.

Otherwise the image is `Rows × Columns`, and frame `f` is index `f` of the
**frame axis**: `t` (time) if the Frame Increment Pointer is `(0018,1063)`
(Frame Time) or `(0018,1065)` (Frame Time Vector), as in cine ultrasound,
angiography and fluoroscopy; otherwise `z` (space).

## 4. Output

One image at the archive root ([§12](#12-images)), with no `name` and one level, the
array `"0"`.

<a id="type-dicomarray"></a>**`DicomArray`**, the array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `dimension_names` | array of string | required | the axes: `c` if `S` = 3; the frame axis ([§3](#3-the-image)), `t` or `z`, if the image is not a whole-slide image and `N > 1`; then `y`, `x` |
| `shape` | array of integer | required | 3 for `c`, `N` for the frame axis; then `H`, `W` for a whole-slide image, else Rows, Columns |
| `data_type` | string | required | from [§3](#3-the-image) (**Data type**) |
| `chunk_grid` | object | required | regular, its chunk shape: for `c`, 1 if the pixel data is native with Planar Configuration 1, else 3; for the frame axis, 1, or `N` for 1-bit frames that do not all start on a byte ([§7.5](#75-frames)); then Rows, Columns |
| `fill_value` | number or boolean | required | 0, or `false` for `bool` |
| `codecs` | array of object | required | ([§11](#11-arrays)) `transpose` when `c` is present and its chunk size is 3 (interleaved, as every decoded JPEG, lossless JPEG, JPEG-LS, JPEG 2000 and HTJ2K frame is, and not an RLE frame, which decodes to planar samples); then `bytes` (with `endian` `little` or `big` by the encoding when Bits Allocated is above 8), `imagecodecs_jpeg`, `imagecodecs_ljpeg`, `imagecodecs_jpegls`, `imagecodecs_jpeg2k`, `imagecodecs_htj2k` (with the configuration `{"planar": false}` when `S` = 3: the decoder's default is planar for a stream without a color transform), or `imagecodecs_dicomrle` (with the configuration `{"dtype": D}`, `D` the data type as NumPy writes it, little endian: `"<u2"`, `"\|u1"`); for Bits Allocated 1, zarr-extensions' [`packbits`](https://github.com/zarr-developers/zarr-extensions/tree/main/codecs/packbits) with `padding_encoding` `"none"`, which is bit packing, not TIFF's run-length PackBits |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

**Scale and units.** Each axis's scale and unit:

| axis | scale | unit |
|---|---|---|
| `y`, `x` | if Pixel Spacing (FG, [§2.2](#22-attributes)) is **usable**, its first and second values (the spacing between rows, then between columns). It is usable if it has exactly two string values, both valid decimals and positive. Otherwise 1 | `millimeter` when Pixel Spacing is usable; otherwise none |
| `z` | if Spacing Between Slices (FG) has a first value that is a valid, positive decimal, that value; otherwise 1 | `millimeter` with that value; otherwise none |
| `t` | if the Frame Increment Pointer is Frame Time and Frame Time's first value is a valid, positive decimal `ms`, the scale `ms / 1000`; otherwise 1 (a Frame Time Vector gives each frame's own interval, which a scale cannot) | `second` with `ms / 1000`; otherwise none |
| `c` | 1 | none |

**Translation:** none. A whole-slide image's origin is given in the slide
coordinate system, whose axes are rotated or mirrored against the image's
by Image Orientation (Slide); a cross-sectional image's position is in the
patient's frame, oriented by Image Orientation (Patient). Neither is a
translation along the image's own axes in general.

**omero:** `M` has `"omero"`, an [`Omero`](#type-omero) whose `channels`
are one [`DicomChannel`](#type-dicomchannel) per channel (one when `S` = 1, even though
there is no `c` axis).

<a id="type-dicomchannel"></a>**`DicomChannel`**: an
[`OmeroChannel`](#type-omerochannel) with these members:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | `S` = 1: `gray`, or `index` for `PALETTE COLOR`; `S` = 3: `R`, `G`, `B`, or `Y`, `Cb`, `Cr` for `YBR_FULL` as stored ([§3](#3-the-image)) |
| `color` | string | required | `S` = 1: `FFFFFF`; `S` = 3: `FF0000`, `00FF00`, `0000FF`, or `FFFFFF`, `0000FF`, `FF0000` for `Y`, `Cb`, `Cr` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | required | `{"min": A, "max": Z, "start": a, "end": e}` (below) |
| `inverted` | boolean | optional | `true`, present for `MONOCHROME1` |

`A` and `Z` are the stored values' range for Bits Stored `b`:

| Pixel Representation | `A` | `Z` |
|---|---|---|
| 0 (unsigned) | 0 | `2^b − 1` |
| 1 (signed) | `−2^(b−1)` | `2^(b−1) − 1` |

`a` and `e` are `A` and `Z`, except when `S` = 1 and there is a **VOI
window**: Window Center and Window Width are present with valid first
values `c` and `w`, `w ≥ 1`, and Rescale Slope `m` and Rescale Intercept
`k` are each absent (taken as 1 and 0) or have a valid first value, with
`m ≠ 0`. The window, in rescaled units, is converted to stored values:
`a = (c − w / 2 − k) / m` and `e = (c + w / 2 − k) / m` (`w / 2` first,
then left to right), swapped if `m < 0`.

**Chunks:** frame `f` (or sample `s` of it) is the chunk at
`0/c/<coords>` ([Layout](#layout)). Coords are: for `c`, the sample `s` when planar, else 0;
for the frame axis, `f`; then the frame's tile row and column for a whole-slide
image, else 0 and 0. Every chunk is present. 1-bit frames that do not all start on a byte
([§7.5](#75-frames)) are one chunk, its coords all 0, holding every frame's bits. A chunk holds the frame's
pixel data: for native pixel data, its `Rows × Columns × S` cells (or one
sample's, when planar; its `⌈Rows × Columns / 8⌉` bytes, for Bits Allocated 1); for encapsulated pixel data, the frame's
fragments' data, concatenated, which is one JPEG, lossless JPEG, JPEG-LS, RLE, JPEG 2000 or HTJ2K stream (a
JPEG stream with three samples made explicit about its color transform,
as [§7.5](#75-frames) says). Its ranges are a [`DicomChunk`](#type-dicomchunk).

### 4.1 The palette

A `PALETTE COLOR` image's array `0` holds the stored values, indices into three lookup tables,
which no codec applies. The tables are the array `palette`, each entry a reference to the file.

Each table has a descriptor, of 3 values: its entries `E` (0 means 65536), the stored value `m` that
maps to its first entry, and its bits per entry `d`. A descriptor has the VR US or SS (`m` is then
signed), and in implicit VR is read as US. A file with a segmented table `(0028,1221)`–`(0028,1223)`
has no array `palette`: such a table's entries are commands, which a range of the file does not
hold as entries, and all its tables stay in the file's bytes ([§14](#14-the-sources-bytes)). Otherwise the
input is rejected unless all of these hold, in this order:

- Bits Allocated is 8 or 16;
- the three descriptors are present, of at least 3 values each, and equal;
- `d` is 8 or 16;
- the three tables `(0028,1201)`–`(0028,1203)` are present, of one length `n`, with `n ≥ E`.

An entry has `b` bytes: 2 when `n ≥ 2E`, as most writers store them whatever `d` says, else 1.

<a id="type-dicompalette"></a>**`DicomPalette`**, the array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `dimension_names` | array of string | required | `c`, `i` |
| `shape` | array of integer | required | `[3, E]` |
| `data_type` | string | required | `uint8` for `b` = 1, else `uint16` |
| `chunk_grid` | object | required | regular, its chunk shape `[1, E]` |
| `codecs` | array of object | required | `bytes`, with `endian` by the encoding when `b` is 2 |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

Chunk `palette/c/<k>/0` is the first `b × E` bytes of the value of table `k`, red, green then blue:
one range of source 0. No chunk is copied. A stored value `v` is shown as the entries at
`clamp(v − m, 0, E − 1)`, each scaled from `d` bits by the reader.

## 5. Source metadata

The root's source metadata `S` is the File Meta Information and the dataset in
the DICOM JSON Model, without the members that would make the root large
([§5.1](#51-the-root), [§5.2](#52-the-datasets-as-json)). Everything else the file
holds is in its bytes, which the hierarchy references at `refkv_source/file`
([§14](#14-the-sources-bytes)).

### 5.1 The root

The root's `S` ([§10](#10-attributes)) has these
members (as in revision 25, whose `vzip_source` held the members
the root leaves out, and arrays at the paths it names; a member that named such a path names
bytes of the file instead, **Bulk data URIs**, [§5.2](#52-the-datasets-as-json), or is `true`).

<a id="type-dicomroot"></a>**`DicomRoot`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `preamble` | [`Base64`](#type-base64) | optional | present when the 128 bytes before `DICM` are not all zero: their base64 encoding |
| `meta` | [`DicomDataset`](#type-dicomdataset) | required | the File Meta Information, without the members left out (below) |
| `dataset` | [`DicomDataset`](#type-dicomdataset) | required | the dataset, at every depth, including private attributes and the elements after Pixel Data, without the members left out (below) |
| `pixel_extra` | string | optional | present when native Pixel Data has extra bytes (**Pixel data that no frame holds**, [§5.2](#52-the-datasets-as-json)): `refkv_source/file?offset=<o>&length=<n>`, their range in the file (**Bulk data URIs**) |
| `pixel_unreferenced` | boolean | optional | `true`, present when an Extended Offset Table skips bytes (**Pixel data that no frame holds**) |
| `pixel_unreferenced_headers` | boolean | optional | `true`, present when the bytes skipped also hold the frames' item headers (**Pixel data that no frame holds**) |
| `pixel_fragments` | boolean | optional | `true`, present when a frame of encapsulated pixel data has more than one fragment (**Fragments**, [§5.2](#52-the-datasets-as-json)) |
| `pixel_offset_table` | boolean | optional | `true`, present when the Basic Offset Table of encapsulated pixel data is not empty (**Fragments**) |
| `palette` | object | optional | present when the file has an array `palette` ([§4.1](#41-the-palette)): `{"path": "palette", "first_mapped": m, "bits": d}` |
| `trailing` | string | optional | present when the bytes after the last element that parses (**After Pixel Data**, [§5.2](#52-the-datasets-as-json)) are not empty: `refkv_source/file?offset=<o>&length=<n>`, their range in the file (**Bulk data URIs**) |

The members of the File Meta Information and of the top-level dataset that
would make the root large are left out of the root's `meta` and `dataset`;
they are recoverable only from the file, `refkv_source/file` ([§14](#14-the-sources-bytes)). A member's
**size** is the length in UTF-8 of what ECMAScript's `JSON.stringify` writes
for its value (no whitespace), and an object's size that of the object. They
are left out, in this order:
1. the top-level dataset's Per-frame Functional Groups Sequence
   `(5200,9230)`, gathered (**Gathered sequences**, below);
2. every other member of `meta` or `dataset` (an attribute, or
   `duplicates`) whose size is more than 16384 bytes;
3. then, while the sizes of the root's `meta` and `dataset` together are
   more than 65536 bytes, the largest member left in either; of members of
   equal size, the first by name (in code-unit order, so `duplicates` after
   the tags), and `meta`'s before `dataset`'s.

The root records nothing of the members it leaves out. `S` always has `meta` and `dataset`,
so the root always has its source metadata member.

### 5.2 The datasets as JSON

The datasets are in the DICOM JSON Model (PS3.18 §F.2), with one addition,
`duplicates`. A dataset is a JSON object with one member per attribute,
named by its tag as eight uppercase hexadecimal digits (`"00280010"`). The
order of the members is not significant
([§13](#13-source-metadata-as-json)). The layout
elements (**Layout**, below) are omitted, as PS3.18 §F.2 asks of group
lengths; every other element is kept, a group length or an offset table
included. Of elements with the same
tag in a dataset, the first is the attribute; the later ones are the
dataset's member `duplicates`.

<a id="type-dicomdataset"></a>**`DicomDataset`**, a dataset:

| member | type | presence | value |
|---|---|---|---|
| `"<tag>"` | [`DicomAttribute`](#type-dicomattribute) | optional | one member per attribute, named by its tag as eight uppercase hexadecimal digits (`"00280010"`): of elements with the same tag, the first |
| `duplicates` | array of object of [`DicomAttribute`](#type-dicomattribute) | optional | present only when there are any: an array, in file order, of objects that each have one member, named by the tag, whose value is the attribute, the later elements with that tag |

An attribute is `{"vr": VR}` with, when it has a value, `"Value"`,
`"InlineBinary"` or `"BulkDataURI"` (or, in the items of a gathered sequence,
`"Gathered"`; and, for a gathered sequence, `"Structures"` in place of `"Value"`:
**Gathered sequences**, below), and `"LittleEndian"` where the next list says.

<a id="type-dicomattribute"></a>**`DicomAttribute`**, an attribute (at most one of `Value`,
`InlineBinary`, `BulkDataURI`, `Gathered` and `Structures` is present):

| member | type | presence | value |
|---|---|---|---|
| `vr` | string | required | `VR`, two uppercase letters, by the next list |
| `Value` | array of [`Text`](#type-text), `null`, number (a `DS` value that is one exactly), [`Integer`](#type-integer) (an `IS` value, and `SL SS UL US SV UV`), [`Float`](#type-float) (`FL FD`), string (an `AT` tag, eight uppercase hexadecimal digits), [`DicomPersonName`](#type-dicompersonname) or [`DicomDataset`](#type-dicomdataset) | optional | the value, when it has one translated so: its items by its VR (**Explicit VR**, below); for a sequence, its items' datasets (`[]` when it has none, a gathered sequence without items included) |
| `InlineBinary` | [`Base64`](#type-base64) | optional | the value's bytes, by its VR (**Explicit VR**, **Character sets**) or because it is a binary value of at most 64 bytes (**Large values**) |
| `BulkDataURI` | string | optional | a large value (**Large values**), a sequence's bytes (**Sequences that the profile does not walk**) or nested Pixel Data (**Pixel Data**): `refkv_source/file?offset=<o>&length=<n>`, its range in the file (**Bulk data URIs**) |
| `Gathered` | boolean | optional | `true`: a value in the items of a gathered sequence, the value of the attribute at path `s/<i>/<p>` in the file (**Gathered sequences**) |
| `Structures` | array of [`DicomDataset`](#type-dicomdataset) | optional | a gathered sequence with at least one item, in place of `Value`: its items' distinct structures (**Structures**) |
| `LittleEndian` | boolean | optional | `true`, present with `InlineBinary`, `BulkDataURI` or `Gathered` on an explicit `UN` element in explicit VR big endian (**Without a stated VR**) |

<a id="type-dicompersonname"></a>**`DicomPersonName`**, a `PN` value (`null` when none of its
groups is present):

| member | type | presence | value |
|---|---|---|---|
| `Alphabetic` | [`Text`](#type-text) | optional | the text before the first `=`, present when not empty |
| `Ideographic` | [`Text`](#type-text) | optional | the text between the first and second `=`, present when not empty |
| `Phonetic` | [`Text`](#type-text) | optional | the text after the second `=`, present when not empty |

The translation:

- **Explicit VR.** `VR` is the element's. Its value is translated by VR:

  | VR | member | its items |
  |---|---|---|
  | `AE AS CS DA DS DT IS LO PN SH TM UC UI` | `Value` | the value's bytes split at each backslash (byte `5C`), each a text value (below) |
  | `LT ST UT UR` | `Value` | one value, a text value (below) |
  | `AT` | `Value` | each 4 bytes, a `u16` group and a `u16` element in the dataset's byte order, as eight uppercase hexadecimal digits |
  | `FL FD SL SS UL US SV UV` | `Value` | the values, numbers by [§13](#13-source-metadata-as-json) ([`Float`](#type-float) for `FL FD`, [`Integer`](#type-integer) for the others) |
  | `OB OD OF OL OV OW UN` | `InlineBinary` | the bytes in base64, as stored (in the dataset's byte order; an explicit `UN` value in little endian, below) |
  | `SQ` | `Value` | an array of its items' datasets ([`DicomDataset`](#type-dicomdataset)) |

  - **Text values.** Each value of the first two rows has
    its trailing bytes `20` and `00` removed and, except for `LT ST UT UC
    UR`, its leading bytes `20`; it is then text by
    [§13](#13-source-metadata-as-json) (UTF-8 if
    valid, else ISO 8859-1, so that its bytes are kept: Specific Character
    Set is not applied, and is in the dataset for a reader who decodes the
    bytes). An empty value is `null`. An `IS` value of the form
    `[+-]?[0-9]+` is that integer, exact (an
    [`Integer`](#type-integer)), when it is a valid `IS`: at most
    12 characters (trimmed), and from −2^31 to 2^31 − 1 (PS3.5 Table 6.2-1); any
    other is its text, as a value that is no number is
    ([§13](#13-source-metadata-as-json)). A `DS` value that
    matches the pattern of [§2.2](#22-attributes) is a number when it is one exactly: its
    binary64 value `v` ([spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic))
    is finite, and the text's decimal value equals that of the shortest
    decimal string that rounds to `v` (which ECMAScript's
    `Number::toString` and Python's `repr` write). Both are compared as
    decimals, without leading and trailing zeros: `0.1`, `1.10` and
    `-0` are numbers; `9007199254740993` and
    `0.1000000000000000055511151231257827`, which no binary64 value is, are
    not. A value is at most 2^16 bytes (a longer one is an array, below),
    so one whose digits are not all zero and whose exponent has more than 5
    digits without its sign and leading zeros is out of binary64's range
    (above it, or not zero and below every subnormal), and is not a number:
    the exponent is not converted. Any other `DS` or `IS` value stays text. A `PN` value is split at
    its first two `=` into the `Alphabetic`, `Ideographic` and `Phonetic`
    groups, of which the non-empty ones are members of an object, a
    [`DicomPersonName`](#type-dicompersonname) (`null` if none is).
  - **Not whole values.** An `AT` or numeric value whose length is not a
    multiple of its value size (4 for `AT`, else that of its data type
    below) is `"InlineBinary"`, its bytes as stored, keeping its VR.
- **Without a stated VR.** An element in implicit VR, or one whose
  explicit VR is `UN`, takes the VR that the **data dictionary** gives its
  tag, and is translated as above with it; if the dictionary gives none, it
  is `UN`, with `"InlineBinary"`. The value of an explicit `UN` element is
  in little endian in every transfer syntax (PS3.5 §6.2.2): in explicit VR
  big endian too, its values (and an array of them) are read in little
  endian, as its items are read in implicit VR little endian (below). The dictionary is
  [rust/refkv-core/src/formats/dicom/dictionary.json](../../rust/refkv-core/src/formats/dicom/dictionary.json)
  (PS3.6 as pydicom 3.0.2 ships it, written by
  [generate_dictionary.py](data/generate_dictionary.py)); it is normative, and a
  new edition of it is a new version of this convention. A tag's VR is,
  by the first row that applies:

  | tag | VR |
  |---|---|
  | in an odd (private) group | `LO` for elements `0010` to `00FF` (the private creators), and none for the others |
  | in `tags` (each VR's tags, as 8 uppercase hexadecimal digits in one string) | its entry's |
  | matched by an entry of `masks`, where `x` matches any hexadecimal digit (the repeating groups, such as `60xx0010`) | the VR of the first entry that matches it |
  | any other | none |

  Tags whose registered VR is ambiguous (`US or SS`, `OB or OW`, ...) are
  not in the dictionary, so they stay `UN`: their VR would depend on other
  elements. An element whose dictionary VR is `SQ` and whose length is
  defined is read as a sequence (in implicit VR little endian when the
  element was explicit `UN`, PS3.5 §6.2.2); if that breaks a rule of the
  next paragraph, it is `UN`, with its bytes. An element of undefined
  length is a sequence, `SQ`.

  In explicit VR big endian, an attribute of an explicit `UN` element whose
  value is bytes for a reader to translate (`"InlineBinary"`,
  `"BulkDataURI"` or `"Gathered"`) also has the member `"LittleEndian":
  true`: those bytes are in little endian, not in the dataset's byte order
  (a `uint8` array keeps no byte order, and one gathered column can hold
  both).
- An element of length 0 has no value.
- A sequence of undefined length is `SQ` (also when its VR is `UN`, whose
  items are then in implicit VR little endian).
- **Pixel Data.** The top-level Pixel Data is `{"vr": VR}` (`"OW"` in
  implicit VR), without a value: its value is the image. Pixel Data of
  undefined length nested in an item (an encapsulated icon image) has, when
  its fragment sequence has an item, a `BulkDataURI` naming its value: its
  items, from the first to the end of its Sequence Delimitation Item
  (**Bulk data URIs**).

**Character sets.** A dataset's **character set** is given by its first
element `(0008,0005)` (Specific Character Set) of defined length, for the
elements after it; for those before it, and in a dataset without one, it is
the character set in effect for the item's sequence in the dataset that
holds it, which the item thus inherits. The top-level dataset starts with none, and the File
Meta Information has none. It is **multibyte** if one of its values (its
bytes split at `5C`, each without leading and trailing bytes `20` and `00`)
is `GB18030`, `GBK`, `ISO 2022 IR 58`, `ISO 2022 IR 87`, `ISO 2022 IR 149` or
`ISO 2022 IR 159`: the character sets in which the bytes `5C` (`\`) and `3D`
(`=`) occur inside a character. Under a multibyte character set, a value of
VR `LO`, `PN`, `SH` or `UC` (the VRs that are split at `5C`, `PN` also at
`3D`, and to which the character set applies) is `"InlineBinary"`: its
bytes as stored, not split, trimmed or decoded, which a reader decodes with
the character set. Other values are translated as above: the other split
VRs hold only ASCII, and `LT ST UT` are not split, so that their bytes are
kept by [§13](#13-source-metadata-as-json).

**Large values.** A value that is too large for JSON is the attribute
`{"vr": VR, "BulkDataURI": U}`, where `U` names the value's bytes in the file
(**Bulk data URIs**, below). In the items of a
gathered sequence, every value is gathered instead (below). The large values:

| value | large when |
|---|---|
| a binary VR (`OB OD OF OL OV OW UN`) | its value is more than 64 bytes |
| an `AT` or numeric value that is not whole values | it is more than 64 bytes |
| a numeric VR (`FL FD SL SS UL US SV UV`) | it has more than 64 values |
| a `DS` or `IS` value | it has more than 64 values (more than 63 bytes `5C`) |
| a text VR | its value is more than 2^16 bytes |

A binary value of at most 64 bytes is `"InlineBinary"`, in base64.

**Bulk data URIs.** A `BulkDataURI`, and the root's `pixel_extra` and `trailing`
([§5.1](#51-the-root)), are `refkv_source/file?offset=<o>&length=<n>`: a URI reference, relative
to the file's hierarchy, to the entry that references the file whole, `refkv_source/file`
([§14](#14-the-sources-bytes)), with the byte range as dcm4che writes
one: `o` the offset of its first byte in the file and `n` its byte count, each in decimal without
leading zeros (`n` is at least 1). The range of a value is its value field; of encapsulated Pixel
Data, its value field from its first item to the end of its Sequence Delimitation Item.

**Layout.** These elements are omitted, and every other element but Data Set
Trailing Padding is kept:
- a group length `(gggg,0000)` of defined length, of an even group `gggg`,
  that is the only element of its tag in its dataset, whose VR is `UL`
  (or that is in implicit VR) and whose value is 4 bytes, when its value is
  the length of its **run**: the bytes from its end to the start of the
  next element of its dataset whose group is not `gggg` (or to the end of
  the dataset's elements: the end of an item's dataset of defined length,
  the start of its item delimiter, the end of the File Meta Information,
  or, for the top-level dataset, the end of the elements after Pixel Data,
  before `trailing`). In the top-level dataset, Pixel Data is an element of
  the run that ends where Pixel Data ends (below). A group length of a
  private (odd) group, one of another VR or length, one whose value is not
  its run's length, and one of a tag that occurs twice in its dataset (all
  of that tag) are kept;
- the Extended Offset Table `(7FE0,0001)` and its lengths `(7FE0,0002)`,
  when the profile reads the frames from them (encapsulated pixel data,
  [§7.5](#75-frames)): the first element of each tag in the top-level
  dataset, before Pixel Data. A later element of such a tag is a member of
  `duplicates` (the omitted one is the first). An offset table in native
  pixel data's dataset, in an item, in the File Meta Information or after
  Pixel Data is kept.

Data Set Trailing Padding is not kept either (above).

**Gathered sequences.** A sequence is **gathered** when it is not in an
item of a gathered sequence and it is the top-level Per-frame Functional
Groups Sequence `(5200,9230)` (the sequence at path `dataset/52009230`,
whatever its items), or it has more than 64 items (at any depth of the File
Meta Information or the dataset, a duplicate or an element after Pixel Data
too). An outer sequence of more than 64 items is thus gathered, and the
sequences in its items are not. Let `s` be the sequence's path and `F` its
number of items.

Every value in its items, at any depth (every attribute of defined length
that has a value and is not a sequence, and the bytes of a sequence that
breaks a rule, below; not encapsulated pixel data, which is as above), is
gathered with the values of the other items, column-wise, so that the
items' JSON keeps only their structure. Each such attribute is
`{"vr": VR, "Gathered": true}`. Its value is that of the attribute at path
`s/<i>/<p>` (**Paths**, below) in the file, where `i` is its item's index and `p` its
path within the item (its path, below, without `s/<i>/`); its **column** is
the values of every item at one `p`. An attribute without a value is
`{"vr": VR}`, and a sequence is `{"vr": "SQ", "Value": [...]}`, its items
written so in turn.

**Structures.** Written so, an item is its **structure**: its attributes'
VRs, its sequences' items, its `duplicates`, and the markers, without its
values; items that differ only in their values have equal structures (as
JSON values). When the sequence has at least one item, its attribute is
`{"vr": "SQ", "Structures": [...]}`, the distinct structures in order of
their first item. The JSON thus grows with the distinct structures, not
with the items. A reader rebuilds item `i` from the file, the item at path `s/<i>`:
its structure is one of `Structures`, and each attribute
`{"vr": VR, "Gathered": true}` at path `p` takes as its value the value of the
attribute at `s/<i>/<p>`, read as above (in little endian when the attribute
has `"LittleEndian"`). A gathered sequence without items is
`{"vr": "SQ", "Value": []}`.

The bounds below weigh each column as revision 25 stored it, as an array, except that an `IS`
value has typed values only when every value is a valid `IS` ([§5.2](#52-the-datasets-as-json)),
where revision 25 took one of up to 19 digits within int64.
Each value has **typed values**, of a data type:

| value | typed values |
|---|---|
| a numeric VR: `FL`, `FD`, `SL`, `SS`, `UL`, `US`, `SV`, `UV` | its values as `float32`, `float64`, `int32`, `int16`, `uint32`, `uint16`, `int64`, `uint64` respectively, in the byte order in which it is stored |
| a binary VR: `OB`, `OD`, `OF`, `OL`, `OV`, `OW`, `UN` | its values as `uint8`, `float64`, `float32`, `uint32`, `uint64`, `uint16`, `uint8` respectively, in the byte order in which it is stored |
| a `DS` value of at most 2^16 bytes whose every value (split and trimmed as above) is a number by the rule above | those numbers as `float64`, in little endian |
| an `IS` value of at most 2^16 bytes whose every value is a valid `IS`, which is an integer (above: of the form `[+-]?[0-9]+`, at most 12 characters, from −2^31 to 2^31 − 1) | those integers as `int64`, in little endian |
| a value of another VR (text, `AT`, the bytes of a sequence), or whose length is not a multiple of its value size | its bytes as stored, as `uint8` |

A
column's **rows** are of `b` bytes when the values' typed values all have
the same data type, length (`b`) and byte order, of at most 2^24 bytes, or
else when the values' bytes as stored all have the same length (`b`), of at
most 2^24 bytes; otherwise it is a **family**. Of its `F` items, `n` have
the value; a column of rows is **sparse** when `2n < F`.

**Bounds.** Let `L` be the sequence's length: its value's length, or, for
a sequence of undefined length, the bytes from its value's start to its
sequence delimiter. A path's **cost** is, for a family, `8 × (F + 1)` plus
its members' lengths; for a column of rows of `b` bytes, `n × b` when it
is sparse, else `F × b`. A sequence that would be gathered is not, and is
instead its bytes, as a sequence that breaks a rule is (below: `SQ`, or
`UN` for an implicit or `UN` element, by the binary rule; for undefined
length, the `L` bytes above), when:
- its items have more than 1024 distinct paths `p` with a gathered value
  (not counting group lengths that are layout);
- or the size of its `Structures`, as the output would hold them, is more than 65536 bytes;
- or the sum of its paths' costs is more than `16 × L`.

So the gathered JSON stays bounded. (The file has the sequence's items either
way: these bounds decide its JSON only.)

**Paths.** An attribute's path is that of its dataset, then its tag:

| what | path |
|---|---|
| the File Meta Information | `meta` |
| the dataset | `dataset` |
| item `i` of a sequence at path `p` | `p/i` |
| an attribute, for example `(0028,3006)` of the dataset | its dataset's path, then its tag: `dataset/00283006` |
| the `k`-th duplicate (from 0) of a dataset at path `d`, of tag `t` | `d/duplicates/<k>/<t>` |

**Sequences that the profile does not walk.** The profile checks the
structure of every element it walks:
- every element of the top-level dataset;
- the elements of sequences of undefined length;
- the elements of the two sequences of [§2.2](#22-attributes)
  ([§7.3](#73-datasets-and-sequences)).

The source metadata also walks the other sequences of defined length, by
the same rules. It never rejects the input.

When one of them breaks a rule (an element runs past its container, an
unknown VR, items nested deeper than 64, the depth of [§7.3](#73-datasets-and-sequences) whatever a
caller's `dicom.max_depth`, a tag other than an item where one is expected), it is `SQ` with its
bytes by the binary rule above. Every sequence of defined length is read so here, the two the
profile walks included (which the profile itself walks within the caller's `dicom.max_depth`);
items within one nested deeper than a caller's lower `dicom.max_depth` refuse the input with that
budget's error, `budget: items nested more than <limit> deep (limit "dicom.max_depth")`. The
bytes are:
`{"vr": "SQ", "InlineBinary": B}` when they are at most 64 bytes, else
`{"vr": "SQ", "BulkDataURI": U}` (gathered, in the item of a gathered
sequence). A sequence that only the dictionary types (an implicit or `UN`
element) is `UN` instead, by the same rule.

**After Pixel Data.** The elements after the top-level Pixel Data are
read, in the dataset's encoding, as long as each one's header lies within
the file and has a known VR, its tag is not of group `FFFE`, no earlier
element of the top-level dataset has its tag (a duplicate ends them), and,
if its length is defined, its value lies within the file. Such an element
of defined length is translated as in the rest of the dataset: a sequence
that breaks a rule is its bytes, as above, and the elements go on after
it. An element of undefined length is a sequence with its items (an `SQ`
or `UN` element in explicit VR; any other explicit VR ends them), read as
in the rest of the dataset; if it breaks a rule outside the sequences of
defined length that it holds (which keep their bytes instead), it ends
them, since where it ends is not known. The element that ends them is not
translated, and the bytes from its start to the end of the file, if any,
are `trailing`. Items after Pixel Data are read within 64 levels whatever a caller's
`dicom.max_depth`, and items nested deeper than a caller's lower one refuse the input with that
budget's error.

Pixel Data ends:

| pixel data | Pixel Data ends |
|---|---|
| native | after its value |
| encapsulated | after its sequence delimiter. With an Extended Offset Table, whose fragments the profile does not walk, that is after the frame's item that ends last, plus the delimiter if it follows there |

**Pixel data that no frame holds.**
- **Native.** With `B`, `F` and `N` as in
  [§7.5](#75-frames), the bytes of
  Pixel Data's value after its `N × F` bytes of frames, unless they are
  none or one byte `00`, are the root's `pixel_extra`.
- **Extended Offset Table.** The profile does not check the frames' item
  headers. When, for every frame `f`, the 8 bytes at `q + EOT[f]` are an
  item header for the frame's data: the tag `(FFFE,E000)` and the length
  `EOTL[f]` (in little endian), the frames' items are the ranges
  `(q + EOT[f], 8 + EOTL[f])` (item header and data). Otherwise, the
  frames' items are their data alone, the ranges `(q + EOT[f] + 8,
  EOTL[f])`, every frame's 8 bytes before its data are kept with the bytes
  between the items, and `pixel_unreferenced_headers` is `true`. The items
  are taken in order of offset (then of length). Member `k`, for `k` from 0
  to `N − 1`, is the bytes from the end of the items before the `k`-th (the
  largest end so far, or `q` for `k = 0`) to the start of the `k`-th, and
  is empty if that start is not after that end. When one member is not
  empty (always, with `pixel_unreferenced_headers`), the root's
  `pixel_unreferenced` is `true`.

**Fragments.** Without an Extended Offset Table, a frame of encapsulated
pixel data is the data of its fragments without their item headers, and of
its empty fragments nothing ([§7.5](#75-frames)). When a frame has more
than one fragment (empty ones included), the root has `pixel_fragments`.
`pixel_offset_table` is `true` when the Basic Offset Table is not empty.

## 6. Example

The root of an explicit VR little endian secondary capture image with a
referenced image sequence and shared functional groups
(`https://example.org/a.dcm`):

```json
"refkv_zarrified": {
  "profile": "dicom",
  "version": 0,
  "source": {
    "url": "https://example.org/a.dcm"
  },
  "dicom": {
    "meta": {
      "00020001": {
        "vr": "OB",
        "InlineBinary": "AAE="
      },
      "00020002": {
        "vr": "UI",
        "Value": [
          "1.2.840.10008.5.1.4.1.1.7"
        ]
      },
      "00020003": {
        "vr": "UI",
        "Value": [
          "1.2.826.0.1.3680043.8.498.54895542129125825857839641277016018109"
        ]
      },
      "00020010": {
        "vr": "UI",
        "Value": [
          "1.2.840.10008.1.2.1"
        ]
      },
      "00020012": {
        "vr": "UI",
        "Value": [
          "1.2.826.0.1.3680043.8.498.1"
        ]
      },
      "00020013": {
        "vr": "SH",
        "Value": [
          "PYDICOM 3.0.2"
        ]
      }
    },
    "dataset": {
      "00080016": {
        "vr": "UI",
        "Value": [
          "1.2.840.10008.5.1.4.1.1.7"
        ]
      },
      "00080018": {
        "vr": "UI",
        "Value": [
          "1.2.826.0.1.3680043.8.498.54895542129125825857839641277016018109"
        ]
      },
      "00080060": {
        "vr": "CS",
        "Value": [
          "OT"
        ]
      },
      "00081110": {
        "vr": "SQ",
        "Value": [
          {}
        ]
      },
      "00081140": {
        "vr": "SQ",
        "Value": []
      },
      "00082112": {
        "vr": "SQ",
        "Value": [
          {
            "00081150": {
              "vr": "UI",
              "Value": [
                "1.2.840.10008.5.1.4.1.1.7"
              ]
            },
            "00081155": {
              "vr": "UI",
              "Value": [
                "1.2.826.0.1.3680043.8.498.72746325067103167969493458029025673857"
              ]
            },
            "0040A170": {
              "vr": "SQ",
              "Value": [
                {
                  "00080100": {
                    "vr": "SH",
                    "Value": [
                      "121327"
                    ]
                  },
                  "00080102": {
                    "vr": "SH",
                    "Value": [
                      "DCM"
                    ]
                  },
                  "00080104": {
                    "vr": "LO",
                    "Value": [
                      "Full fidelity image"
                    ]
                  }
                }
              ]
            }
          },
          {}
        ]
      },
      "00280002": {
        "vr": "US",
        "Value": [
          1
        ]
      },
      "00280004": {
        "vr": "CS",
        "Value": [
          "MONOCHROME2"
        ]
      },
      "00280010": {
        "vr": "US",
        "Value": [
          5
        ]
      },
      "00280011": {
        "vr": "US",
        "Value": [
          3
        ]
      },
      "00280030": {
        "vr": "DS",
        "Value": [
          9.0,
          9.0
        ]
      },
      "00280100": {
        "vr": "US",
        "Value": [
          8
        ]
      },
      "00280101": {
        "vr": "US",
        "Value": [
          8
        ]
      },
      "00280102": {
        "vr": "US",
        "Value": [
          7
        ]
      },
      "00280103": {
        "vr": "US",
        "Value": [
          0
        ]
      },
      "52009229": {
        "vr": "SQ",
        "Value": [
          {
            "00289110": {
              "vr": "SQ",
              "Value": [
                {
                  "00280030": {
                    "vr": "DS",
                    "Value": [
                      0.2,
                      0.3
                    ]
                  }
                }
              ]
            }
          }
        ]
      },
      "7FE00010": {
        "vr": "OB"
      }
    }
  }
}
```

# Part 2. The profile

The DICOM profile of [spec/zarrify.md](../../spec/zarrify.md) is [§7](#7-dicom-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 7. DICOM profile

**Signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/dicom/profile.json](../../formats/dicom/profile.json)): bytes 128–131 of `H` are `44 49 43 4D`
(`DICM`). It is tested first, so a file whose 128-byte preamble holds a TIFF header, as
dual-personality files and some writers' preambles do, is read by this profile.

The input is one DICOM Part 10 file (PS3.10): a 128-byte preamble, `DICM`,
the File Meta Information, then a dataset whose last element read is Pixel
Data. One file is one image with one pyramid level; a whole-slide image's
other levels are other files.


### 7.1 Elements

All integers below are unsigned. An **element** at offset `p` is read in an
**encoding**: explicit or implicit VR, little or big endian.

- **Tag:** a `u16` group and a `u16` element number, in the encoding's byte
  order; the tag is written `(gggg,eeee)`.
- **Explicit VR:** the tag of an element that is not an item or a delimiter is
  followed by a VR, two bytes that MUST be one of `AE AS AT CS DA DS DT FD FL IS
  LO LT OB OD OF OL OV OW PN SH SL SQ SS ST SV TM UC UI UL UN UR US UT UV`, else
  the input is rejected.
- **Header:** after the tag come, by the element:

  | element | after the tag | the value starts at |
  |---|---|---|
  | **items and delimiters:** a tag of group `FFFE`, in every encoding | a `u32` length in the encoding's byte order (without a VR) | `p + 8` |
  | **implicit VR** (the element has no VR) | a `u32` length | `p + 8` |
  | **explicit VR**, VR `OB OD OF OL OV OW SQ SV UC UN UR UT UV` | the VR, two bytes that are not read, then a `u32` length | `p + 12` |
  | **explicit VR**, the other VRs | the VR, then a `u16` length | `p + 8` |

A length of `FFFFFFFF` is **undefined**. An element's header (its 8 or 12
bytes) MUST lie within its **container** ([§7.3](#73-datasets-and-sequences)), and so MUST a value of
defined length: a value that starts at `w` with defined length `n` ends at
`w + n`, where the next element starts.

### 7.2 File

- **Preamble:** the file MUST be at least 132 bytes long and bytes 128–131
  MUST be `DICM` (which is how [§1.2](../../spec/zarrify.md#12-input) selected this profile).
- **File Meta Information** starts at offset 132, in explicit VR little
  endian. It is the run of elements, from there, whose group (the `u16`
  little-endian at the element's start) is `0002`; it ends at the first
  element whose group is not `0002`, or where fewer than 2 bytes remain in
  the file. Its container is the file. A meta element of undefined length
  rejects the input.
- **Transfer syntax:** the meta element `(0002,0010)` (Transfer Syntax UID)
  is required, and its VR MUST be `UI`. Its value, a string (the
  convention [§2.2](#22-attributes)), MUST be one of the table of
  [the convention §2.1](#21-transfer-syntax),
  which gives the dataset's encoding and the pixel data's form.
- **Dataset:** the **top-level dataset** starts where the File Meta
  Information ends and is read in the transfer syntax's encoding. Its
  container is the file. The other meta elements, including the group
  length `(0002,0000)`, are walked as elements but not otherwise read.

### 7.3 Datasets and sequences

A **dataset** is a run of elements. The top-level dataset runs until its
first element with tag `(7FE0,0010)` (Pixel Data): that element's header is
read, and the walk stops there. Elements after it are not read. Reaching the
end of the file first (no Pixel Data) rejects the input.

Each element of a dataset is one of these, by the first that applies:

1. **Group `FFFE`:** `(FFFE,E00D)` ends an item of undefined length (below).
   Any other group-`FFFE` tag, and `(FFFE,E00D)` anywhere else, rejects the
   input.
2. **Undefined length.** In explicit VR, the VR MUST be `SQ` or `UN`, or
   (for tag `(7FE0,0010)` only) `OB` or `OW`, else the input is rejected.
   - Tag `(7FE0,0010)` (pixel data nested in an item, for example an icon
     image) is **encapsulated**: its value is a fragment sequence ([§7.5](#75-frames)),
     whose items are read in the dataset's byte order and are not parsed.
   - Otherwise the element is a **sequence** of undefined length, read in
     the dataset's encoding, except that a VR of `UN` means its items are
     in implicit VR little endian (PS3.5 §6.2.2).
3. **Defined length, tag `(5200,9229)` or `(0028,9110)`** (the two sequences
   [the convention §2.2](#22-attributes) reads): a sequence of defined length, in the dataset's encoding. In
   explicit VR its VR MUST be `SQ`, else the input is rejected.
4. **Any other defined length:** the value is skipped, whatever its VR (a
   sequence of defined length is not walked).

A **sequence** is a run of **items**. Each item is an element of tag
`(FFFE,E000)`; any other tag where an item is expected rejects the input,
except that:

- a sequence of undefined length ends with the element `(FFFE,E0DD)`, whose
  length MUST be 0. Its items are within the container of the element that
  holds the sequence;
- a sequence of defined length `n` whose value starts at `w` ends exactly at
  `w + n`, which is its items' container.

An item's value is a dataset. With defined length `m` starting at `w`, that
dataset's elements run from `w` to exactly `w + m` (their container). With
undefined length, they run until an element `(FFFE,E00D)`, whose length MUST
be 0, within the item's own container.

**Depth.** The top-level dataset has depth 0, and an item's dataset has the
depth of the dataset holding its sequence, plus 1. An item at a depth above
64 is past the budget `dicom.max_depth`, which a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): the input is a budget error naming it.

Of elements with the same tag in a dataset, the first is used (the
convention's source metadata keeps the others); tags are not otherwise
required to be in order. Every element walked is checked as this
section says, whether or not [the convention §2.2](#22-attributes) reads it.

### 7.4 Rejection

The input is rejected when a rule of this profile fails, and when the
convention gives it no layout: wherever its [§2](#2-the-source)–[§4](#4-output) say that the input is
rejected, or that something MUST hold and it does not. The source
metadata ([the convention §5](#5-source-metadata)) never rejects the input.

### 7.5 Frames

Let `F = ⌈Rows × Columns × S × Bits Allocated / 8⌉`, a frame's
size. Let `v` be the start of the top-level Pixel Data value and `n` its
length.

**Native.** The Pixel Data length MUST be defined, its value MUST lie
within the file (`v + n` at most the file's size; this is checked before
anything is computed from `n` or `N`), and `n ≥ N × F` (extra bytes, such
as a padding byte, are not part of a frame: [the convention §5](#5-source-metadata) keeps them).
In explicit VR big endian,
Pixel Data with VR `OW` and Bits Allocated 1 or 8 is rejected (its bytes are
swapped in 16-bit words). Frame `f` is the range `(0, v + f × F, F)`; when
`S` is 3 and Planar Configuration is 1, sample `s` of the frame is the range
`(0, v + f × F + s × F / 3, F / 3)`.

**Bits Allocated 1.** Let `b = Rows × Columns`, a frame's bits. Frames follow each other without
padding, so a frame starts on a byte when `f × b` is a multiple of 8. When `b` is a multiple of 8
or `N` is 1, each frame is a chunk, as above. Otherwise the frames are one chunk, the range
`(0, v, F')` with `F' = ⌈N × b / 8⌉`, and `n ≥ F'` replaces `n ≥ N × F`. This is the rule of the
safetensors profile's packed tensors
([safetensors.md §8.3](../safetensors/spec.md#83-chunks)): a reader decodes a chunk from its first bit, so
a chunk starts on a byte.

**Encapsulated.** The Pixel Data length MUST be undefined. Its value is a
**fragment sequence**, read in little endian: items `(FFFE,E000)` of defined
length (undefined rejects the input), ended by `(FFFE,E0DD)` whose length
MUST be 0; any other tag rejects the input. Item headers are 8 bytes, as in
[§7.1](#71-elements), and an item's **data** is its value. The first item, at `v`, is the
**Basic Offset Table** (BOT): its length `L` MUST be a multiple of 4, and its
data is `L / 4` `u32` offsets. The **fragments** are the items after it,
starting at `q = v + 8 + L`. A fragment's **position** is the offset of its
item tag minus `q`.

The frames' fragments are found by the first of these that applies.

1. **Extended Offset Table.** If `(7FE0,0001)` or `(7FE0,0002)` is present,
   both MUST be, each with exactly `N` values, and the BOT MUST be empty
   (`L = 0`). Frame `f` is one fragment, whose data is the range
   `(0, q + EOT[f] + 8, EOTL[f])`. The frames' items, the ranges
   `(q + EOT[f], 8 + EOTL[f])` of each frame's 8 bytes before its data and
   its data, MUST NOT overlap (taken in order of offset, then of length,
   each MUST start at or after the end of the one before it); otherwise the
   input is rejected. The fragments' item headers do not
   decide the frames, nor does the end of the sequence: neither is checked,
   and the input is not rejected for them. [The convention §5](#5-source-metadata) reads each
   frame's 8 bytes at `q + EOT[f]`, and keeps them, with the bytes between
   the frames' items, when one is not an item header `(FFFE,E000)` of
   length `EOTL[f]`.
2. Otherwise every fragment's item header is read, up to and including
   the `(FFFE,E0DD)` that ends the sequence, all within the file. There
   MUST be at least one fragment.
   - **BOT not empty:** `L / 4` MUST equal `N`; the offsets MUST start at 0,
     be strictly increasing, and each MUST be the position of a fragment.
     Frame `f` is the fragments whose positions are from its offset to
     before the next frame's (for the last frame, to the end).
   - **Empty BOT:** if there are `N` fragments, frame `f` is fragment `f`;
     else if `N = 1`, the frame is every fragment; otherwise the input is
     rejected (fragments are not split into frames by their contents).

A frame's **ranges** are, for each of its fragments in order whose data is
not empty, the range `(0, start of data, length of data)`. A frame with no
ranges rejects the input. The ranges are the frame's stream, without item
headers.

**JPEG color.** For `jpeg` with `S` = 3, the frame's stream is made
explicit about its color transform, as the TIFF profile does for JPEG tiles
([tiff.md §7.3](../tiff/spec.md#73-chunks)): its ranges become `[P, (0, o + 2, m − 2), ...the rest]`, where
`(0, o, m)` is its first range, `m` MUST be more than 2 and the range's
first 2 bytes MUST be `FF D8`, the SOI marker (they are dropped, and `P`
starts with its own), and `P` is the literal range
`FF D8 FF EE 00 0E 41 64 6F 62 65 00 64 00 00 00 00 T`: SOI and an Adobe
APP14 marker with transform `T` = 0 for `RGB` and 1 for `YBR_FULL` and
`YBR_FULL_422`. (Markers of the stream's own, such as JFIF, still apply by
[§11](#11-arrays)'s conventions.)

Every range MUST lie within the file, and every chunk's reference payload
MUST be at most 65519 bytes ([§1.2](../../spec/zarrify.md#12-input)); otherwise the input is rejected.

**Lossless JPEG.** For `ljpeg`, each frame's stream (its ranges, in order) is
read from its start up to its first SOS marker, by ISO/IEC 10918-1's
marker syntax: it MUST start with SOI (`FF D8`); after it, at each marker's place,
bytes `FF` before a marker are skipped, as are TEM (`FF 01`) and RSTn
(`FF D0`–`FF D7`), and any other marker is a segment of 2 bytes, a `u16` big
endian length `l` of at least 2, and `l − 2` bytes, the next marker following
it. A frame header (SOFn: `FF C0`–`FF CF` but `FF C4`, `FF C8`, `FF CC`) gives
the precision `P` (its first byte) and the components `Nf` (its sixth); a DRI
(`FF DD`) the restart interval `Ri` (its first `u16`), which is 0 without
one; and the first SOS (`FF DA`), which MUST follow a frame header, the
components of its scan `Ns` (its first byte), the predictor `Ss` (the byte
after its `Ns` component specifications) and the point transform `Al` (the
low 4 bits of the byte after `Ss` and `Se`). The input is rejected if a
stream ends, or is not a marker (`FF` and a byte other than `00`, `D8`, `D9`)
where one is due, before that SOS; or if, by the last frame header and DRI
before it:

- the frame header is not SOF3 (`FF C3`, lossless, Huffman coded);
- `Nf` or `Ns` is not `S` (the scan holds every component, interleaved);
- `P` is less than 2 or more than Bits Allocated, or, with Pixel
  Representation 1, not Bits Allocated (a decoder gives a sample's `P` bits
  as unsigned, which the array's signed data type reads as stored only at the
  full width);
- `Ss` is not from 1 to 7;
- `Al` is not 0 (a point transform, which loses the low bits), or `Ri` is
  not 0 (restart intervals): imagecodecs' lossless JPEG decoder, which
  `imagecodecs_ljpeg` calls, gives wrong samples for both. None of the 11
  JPEG Lossless files of pydicom's pylibjpeg-data (CT, MR, CR, DX, NM, US
  and secondary capture) has either.

Every frame's markers are read before any is checked: first each frame's
first 512 bytes (or its first range, when shorter), then, for a walk that
needs more, 512 bytes (or to its range's end) from where it stopped, until
every walk ends.

**JPEG-LS.** For `jpegls`, each frame's markers are read in the same way, the frame header being
SOF55 (`FF F7`), and the first SOS giving `Ns`, then, after its `Ns` component specifications, the
interleave mode `ILV` in the place of `Se`. The input is rejected if a stream ends, or is not a
marker where one is due, before that SOS; or if:

- the frame header is not SOF55;
- `Nf` is not `S`;
- its lines and columns are not Rows and Columns;
- `P` is less than 2 or more than Bits Allocated, or, with Pixel Representation 1, not Bits
  Allocated, as for lossless JPEG;
- `ILV` is not 0 with `Ns` 1, or 1 or 2 with `Ns` equal to `S`;
- `Al` is not 0.

The decoder interleaves the samples whatever `ILV` is.

**RLE.** For `dicomrle`, each frame's stream is its fragments, and starts with the header of
PS3.5 [Annex G](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_G.html): a
`u32` number of segments, then `u32` offsets. Each frame's first 8 bytes are read, all in one batch.
The input is rejected if a stream has fewer than 8 bytes, or its number of segments is not
`S × Bits Allocated / 8`, or its first offset is not 64. A frame decodes to its samples in planar
order, so the array has no `transpose`.

**JPEG 2000 and HTJ2K.** For `jpeg2k` and `htj2k`, each frame's SIZ, as far as `S` components, is
read, for every frame at once: its first `42 + 3S` bytes. A frame whose bytes start with a JP2 file's
signature box (`00 00 00 0C 6A 50 20 20 0D 0A 87 0A`, ISO/IEC 15444-1 Annex I) is not checked so
(but `YBR_FULL_422`'s first frame, below): the standard does not allow a JP2 file here, but GDCM has
written them, and a JP2 file's header boxes, which can change what a decoder gives, are not read. The input is rejected if any other frame does
not start a codestream (`FF 4F FF 51`), or is shorter; or if:

- `Csiz` is not `S`;
- the components' signs (the high bit of each `Ssiz`) differ;
- a component's precision (`Ssiz & 0x7F`, plus 1) is more than Bits Allocated;
- a component is signed with Pixel Representation 0;
- with Pixel Representation 1, the components are unsigned and one's precision is not Bits
  Allocated, as for lossless JPEG.

A decoder gives a signed codestream's samples sign-extended to Bits Allocated and an unsigned one's
zero-extended, so these are the frames whose decoded samples are the integers the attributes declare.

**JPEG 2000 of `YBR_FULL_422`.** Such frames are not in the standard's list for this transfer
syntax, and IDC's slides have them. Before the checks above, the first frame's first 51 bytes are
read. The input is rejected unless they start a codestream (`FF 4F FF 51`) whose SIZ gives three
components, the first with `XRsiz` and `YRsiz` of 1 and the others with `XRsiz` 2 and `YRsiz` 1.
OpenJPEG, which imagecodecs calls, takes that pattern for sYCC, upsamples the chroma and converts to
RGB, and the Neuroglancer fork's decoder follows the same rule; a stream labeled so without that
pattern would decode to its samples as stored. Later frames' subsampling is not checked.

### 7.6 Chunk references

Frame `f` (or sample `s` of it) is the entry `0/c/<coords>` of
[the convention §4](#4-output), with its ranges ([§7.5](#75-frames)). Coords are: for `c`, the sample `s` when planar,
else 0; for the frame axis, `f`; then the frame's tile row and column for a
whole-slide image, else 0 and 0.

<a id="type-dicomchunk"></a>**`DicomChunk`**, the reference of frame `f` (or of sample `s` of
it), with `v`, `F`, `q`, `EOT` and `EOTL` as in [§7.5](#75-frames). Its ranges are exactly
one of: the frame; sample `s` of the frame; or the fragments' data, preceded by the Adobe
prefix when the prefix is present:

| part | range | presence | value |
|---|---|---|---|
| the frame | source range `(0, v + f × F, F)` | optional | present for native pixel data, unless `S` is 3 and Planar Configuration is 1, or the frames are one chunk |
| the frames | source range `(0, v, F')` | optional | present for 1-bit frames that do not all start on a byte ([§7.5](#75-frames)) |
| sample `s` of the frame | source range `(0, v + f × F + s × F / 3, F / 3)` | optional | present for native pixel data with `S` 3 and Planar Configuration 1 |
| the Adobe prefix | literal range `P` | optional | present for `jpeg` with `S` = 3, before the fragments' data: the 18 bytes `FF D8 FF EE 00 0E 41 64 6F 62 65 00 64 00 00 00 00 T`, SOI and an Adobe APP14 marker with transform `T` = 0 for `RGB` and 1 for `YBR_FULL` and `YBR_FULL_422` (**JPEG color**, [§7.5](#75-frames)) |
| the fragments' data | source ranges `(0, start of data, length of data)` | optional | present for encapsulated pixel data: one range for each of the frame's fragments whose data is not empty, in order, at least one; with an Extended Offset Table, the one range `(0, q + EOT[f] + 8, EOTL[f])`. After the Adobe prefix, the first range `(0, o, m)` is instead `(0, o + 2, m − 2)`, without its SOI |

No chunk is copied: every chunk is a reference.


### 7.7 Limits

These are deliberate, and follow from the rules above.

- Only the transfer syntaxes of [the convention §2.1](#21-transfer-syntax). Deflate is rejected, as is
  any file whose frames are not single streams that a codec of
  [§11](#11-arrays) decodes.
- HTJ2K frames decode through zarr-python and `imagecodecs_htj2k`. The Neuroglancer fork has no HTJ2K
  decoder yet, so the demo does not show them.
- A signed JPEG-LS frame whose precision is less than Bits Allocated is rejected, as lossless JPEG's
  is: a decoder gives its samples as unsigned.
- A segmented palette has no array `palette` ([§4.1](#41-the-palette)): the indices are the array, and
  the tables are in the file's bytes.
- A lossless JPEG frame with a point transform or restart intervals is
  rejected, though its stream is valid, since the codec's decoder reads it
  wrongly ([§7.5](#75-frames)); so is a signed one whose precision is less
  than Bits Allocated. Each lossless JPEG frame's markers cost a read of
  its first 512 bytes, which a Basic or Extended Offset Table lets the
  reads of all frames batch.
- A file is one level. A whole-slide pyramid spans several files (one per
  level), which the store form joins ([§9](#9-the-store-form)); `TILED_SPARSE` images, and those
  with several focal planes or optical paths, are rejected.
- The frames of a multi-frame image that is not a whole-slide image are
  placed along `t` when the Frame Increment Pointer names Frame Time or
  Frame Time Vector, and along `z` otherwise, whatever they are. An
  enhanced image whose frames span several dimensions (slices, echoes,
  b-values) is still one axis.
- With an empty Basic Offset Table, no Extended Offset Table, and a number
  of fragments other than 1 or `N`, the input is rejected rather than split
  at JPEG markers, which would read pixel data.
- Without an Extended Offset Table, every fragment's item header is read:
  on a large encapsulated file, that is many small reads.
- No modality LUT, VOI LUT, palette or overlay is applied to the pixels;
  only the omero window uses the VOI attributes. A palette's tables are their own array.

A file whose preamble holds a TIFF header, as dual-personality files and
some toolkits write it, is still read by this profile: [§1.2](../../spec/zarrify.md#12-input) tests for `DICM`
first.

### 7.8 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the file: what it found of its image, in DICOM's own
terms, for a projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). Its JSON Schema is
[dicom/description.json](description.json). It holds none of an output's decisions: the axes,
shape, chunks and data type ([§3](#3-the-image), [§4](#4-output)), the frames' axis, the scales and
units, the omero window, a whole-slide image's arrangement and the root's source metadata
([§5](#5-source-metadata)) are the projection's. So are two rejections, which the parser leaves to
an output of the convention: an omero window ([§4](#4-output)) that is not finite
([§1.3](../../spec/zarrify.md#13-arithmetic)), and a chunk whose reference payload is past its limit
([§7.5](#75-frames)). An input that only these reject has an IR and a description.

It is a JSON object with these members:

| member | value |
|---|---|
| `transfer_syntax` | the File Meta Information's Transfer Syntax UID, as text |
| `explicit`, `little` | its encoding: whether the VR is explicit, and whether it is little endian |
| `compression` | its pixel data's compression ([§2.1](#21-transfer-syntax)): `native`, `jpeg`, `ljpeg`, `jpegls`, `jpeg2k`, `htj2k` or `dicomrle` |
| `attributes` | the attributes the profile reads of the image ([§2.2](#22-attributes)), each null when the dataset lacks it (below) |
| `palette` | a `PALETTE COLOR` image's lookup tables ([§4.1](#41-the-palette)), else null (a segmented palette's included): `entries`, the descriptor's count (65536 for 0); `first_mapped`; `bits`; `cell`, an entry's bytes; and `tables`, where the red, green and blue tables' values start in the file |
| `pixel_data` | the top-level Pixel Data: `vr` (null in implicit VR), `offset` and `length`, its value's (4294967295 when undefined), `end`, where it ends, `encapsulated`, and its `structure` (below) |
| `dicom_json` | the file in the DICOM JSON Model (PS3.18 §F.2), as [§5.1](#51-the-root) translates it: `preamble`, the preamble in base64 where it is not all zeros, else null; and `meta` and `dataset`, the File Meta Information's and the dataset's attributes by tag, sorted, every member kept, the Per-Frame Functional Groups Sequence among them. A value kept out of the JSON names its bytes in the file in `BulkDataURI`, as a URI reference relative to the file itself, `?offset=<o>&length=<n>`; the projection puts `refkv_source/file` before it ([§5.2](#52-the-datasets-as-json), **Bulk data URIs**). The size of a gathered sequence's `Structures` (**Bounds**) counts each URI with it |
| `trailing` | the bytes after the last element that parses ([§5.1](#51-the-root)): `offset` and `bytes`; null for none |
| `elements` | the ids of its IR elements ([formats/dicom/source-model.md](source-model.md#elements)) that key its stored arrays ([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)): `pixel_data`, the top-level Pixel Data's; `palette_tables`, the red, green and blue tables' (empty without a palette); and `nested`, each element that keys the Pixel Data of its items, with `count`, how many |

`attributes` has one member per attribute, named by its keyword in snake case: `sop_class_uid`,
`dimension_organization_type` and `photometric_interpretation` as text; `samples_per_pixel`,
`planar_configuration`, `rows`, `columns`, `bits_allocated`, `bits_stored`, `high_bit`,
`pixel_representation`, `total_pixel_matrix_columns`, `total_pixel_matrix_rows`,
`number_of_optical_paths` and `total_pixel_matrix_focal_planes` as integers, their first value;
`number_of_frames`, its first value as a number; `frame_increment_pointer`, the tag it names as eight
uppercase hexadecimal digits; and `window_center`, `window_width`, `rescale_intercept`,
`rescale_slope`, `frame_time`, `pixel_spacing` and `spacing_between_slices`, each value as a number,
or null where it is no finite decimal. `pixel_spacing` and `spacing_between_slices` are the first
item of the Shared Functional Groups Sequence's Pixel Measures Sequence's, when it has them, else
the dataset's.

The `structure` of native pixel data ([§7.5](#75-frames)) is `frame_size`, the bytes of a stored
element (a frame, or every 1-bit frame together where a frame's bits do not end on a byte);
`stored`, the stored elements; and `extra`, the bytes past them (`offset`, `bytes`), or null. Of
encapsulated pixel data it is `items`, each item's offset, its data's offset and its data's length,
the Basic Offset Table's first; `offset_table`, whether that table is not empty; `bounds`, where
frame `f`'s fragments are, `bounds[f]` to `bounds[f + 1]` among the items after the table;
`delimiter`, where the sequence's delimiter is; and `extended_offset_table`, the frames' data
(offset, length), whether their item headers precede them, and `skips`, whether it leaves bytes
between the frames unreferenced, or null.

refkv's projection makes every decision of [§3](#3-the-image) and [§4](#4-output) from the
description, through its plan of the image, and the root's source metadata
([§5.1](#51-the-root)) from `dicom_json`, `pixel_data` and `trailing`: it leaves out the Per-Frame
Functional Groups Sequence and the members that would make the root large, and adds the members
that name the pixel data's extra bytes and the trailing bytes, and those that say it has
unreferenced bytes or fragments. The parser still makes two decisions of the
output: the elements of the frames that its IR names
([formats/dicom/source-model.md](source-model.md#elements)), and whether a sequence is gathered,
whose bound counts the path an output puts before each URI ([§5.2](#52-the-datasets-as-json),
**Bounds**).

## 9. The store form

The store form zarrifies a store input ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) of
DICOM files, such as a series's prefix in `idc-open-data`. The store chooses it when its root has
none of the other store profiles' keys and some key ends in `.dcm` ("Choosing the profile"). It
is in the Python binding alone, whose `refkv.compose` does the joining: the Rust core reads one file
at a time, and a store of DICOM files is rejected by the browser code and the Rust CLI. It reads
what the file form reads ([§7](#7-dicom-profile)), for each file, and no pixel data.

### 9.1 Files

Every key that ends in `.dcm` is a **file**, zarrified by the file form. A file that form rejects is
recorded with its reason ([§9.3](#93-source-metadata)), and the store is rejected only when no file
is left. Any other key is recorded and not read. The files are grouped by the first value of Series
Instance UID `(0020,000E)` (`unknown` for a file without one); a series's **path** is its UID.

### 9.2 A series

A series is one of these **kinds**, by the first that applies. A kind other than `instances` joins
its files with `refkv.compose`; no chunk's bytes change, and a chunk references the file it read.

| kind | when | arrays of its group |
|---|---|---|
| `single` | it has one file | that file's array, as `0` |
| `pyramid` | every file is a whole-slide image ([§3](#3-the-image)) and those of Image Type `(0008,0008)` with the third value `VOLUME` have different shapes, one set of axes and one data type | those files' arrays, largest first by the product of its shape, as `0`, `1`, ... |
| `stack` | no file is multi-frame, all their arrays have one shape, data type, chunk grid, chunk key encoding, fill value, codecs and dimension names, and one Pixel Spacing, and they have an order (below) | one array `0`, the new axis `z` after `c` |
| `instances` | anything else | none: its member `reason` says why |

**Order.** When every file has the same Image Orientation (Patient) `(0020,0037)`, of 6 values within
10^−4 of each other, and an Image Position (Patient) `(0020,0032)` of 3 values, a file's **position**
is its Image Position along the orientation's normal, the cross product of its row and column
cosines, and the files are sorted by it. Two positions within 10^−4 have no order. Otherwise, when every file has
an Instance Number `(0020,0013)`, all different, they are sorted by it. Otherwise they have no order.

**The stack.** The array is as the first file's ([§4](#4-output)), with the new axis of size `N` and
of chunk size 1 at index 1 if the first axis is `c` and at index 0 otherwise. Plane `i`'s chunk at
`c/<c>/<y>/<x>` or `c/<y>/<x>` is the file's chunk at `c/<c>/<i>/<y>/<x>` or `c/<i>/<y>/<x>`. A
`transpose` has the order that puts `c` last. Its image's `z` axis has the unit `millimeter` and the
scale `s` when the gaps between positions are uniform: each within 1% of their mean `s`; else the
axis has the scale 1 and no unit, and each file's position is in the source metadata. Its other axes,
and `omero`, are the first file's.

**The pyramid.** A level's array is its file's, under the level's name. The image's `datasets` are
the levels', each with its file's scale, or, when the files have no Pixel Spacing, the first level's
size over its own along `y` and `x`. A slide's other files (a thumbnail, a label, an overview) are not
levels: they are in `instances`.

### 9.3 Source metadata

The root is a group that declares the convention ([§1](#1-declaration)), with `source.url` the store
URL and `S` a [`DicomStore`](#type-dicomstore). Each series's group, at its path, declares it with a
[`DicomSeries`](#type-dicomseries), and holds an `ome` member unless its kind is `instances`.
Every file's own hierarchy, as the file form gives it, its root's `S` and its own
`refkv_source/file` included, is under its series at `instances/<j>`, `j` its index in `instances`. The arrays of the kinds above
reference the same bytes as those hierarchies do. Every other object of the store that is not empty (a file the file form rejected, an object
that is no file) is referenced whole at the root's `refkv_source/objects/<k>`, and the keys of the
empty objects and of those the listing ignored are the root `refkv_source`'s members `empty` and
`ignored`, each only when it is not empty ([§14](#14-the-sources-bytes)):
so every object of the store is referenced whole, by an instance's `refkv_source/file` or at
`refkv_source/objects/<k>`, or named in `empty`. A series whose path, its UID, has a segment
`refkv_source` (which no valid UID has) rejects the store (`the series '<uid>' would put a node at a
refkv_source path, which is where the store's other objects go`). A store of more than 2^24 objects is rejected,
as every store is ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)). The files' runs
are held to the store's limits `requests` and `bytes_read` in all, as a store run is
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): their requests and the bytes they read,
a rejected file's and the request that opens a remote file included, counted together, against the caller's value or the default for the
store's `o` objects of `Z` bytes (`2^20 + 4 × o` requests, `2^24 + 2 × Z` bytes). A store past one
is a budget error naming it, the message a store run gives (`budget: more than N object reads (limit
"requests")`, `budget: more than N bytes read (limit "bytes_read")`), however its files' runs are
ordered: each file's run is held to what is left of each limit when it starts. Its files' runs probe
no file beside them, so `files` applies to each as the caller sets it.

<a id="type-dicomstore"></a>**`DicomStore`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `series` | array of object | required | each series, by UID: `{"series_instance_uid", "path", "kind", "instances"}`, `instances` the number of its files |
| `rejected` | array of object | when a file was rejected | `{"key", "reason"}`, by key |
| `other_objects` | array of string | when the store has one | the keys not read, by key |

<a id="type-dicomseries"></a>**`DicomSeries`**, a series's `S`:

| member | type | presence | value |
|---|---|---|---|
| `series_instance_uid` | string | required | its UID |
| `kind` | string | required | [§9.2](#92-a-series)'s |
| `reason` | string | when `instances` | why |
| `spacing` | number | when a stack's gaps are uniform | `s` |
| `instances` | array of object | required | each file: `{"key", "path", "sop_instance_uid", "position"}`; `position` for a stack sorted by it, `sop_instance_uid` when the file has one |

A stack's and a pyramid's files are in the order of their array or levels, a pyramid's others after
them by size. An `instances` series's are by key, or by size for a slide.

### 9.4 Limits

This section is informative.

- Files whose keys do not end in `.dcm`, which some archives write, are not read.
- A slide's optical paths and focal planes in files of their own repeat a size, so the slide is
  `instances`; `refkv.compose` can join them, but what their axis is depends on the slide.
- A 4D series, of several times or echoes at each position, repeats a position, so it is
  `instances`.
- Concatenated files, which split one image, are not joined: each is rejected or stands alone.


# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 10. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's DICOM profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in the
file form, none ([§1](#1-declaration)); in the store form, the nodes
[§9.3](#93-source-metadata) names. A node that declares it has, in its attributes, the members of
a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the CMO of [§1](#1-declaration) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root and, in the store form, on each series's group and each file's root at `instances/<j>`; a `NodeProperty` on any other node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "dicom", "version": N, "source": {"url": "<U>"}, "dicom": S}
```

and on any other node `{"dicom": S}`. In the store form, a series's group and a file's root at
`instances/<j>` are roots too, of their series and of their file, and have the root's object: the
series's with `U` the store URL, the file's as the file form gives it, with its `source.size`
([§9.3](#93-source-metadata)); only the root's `refkv_source` has the other node's object, when it
has source metadata. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§5](#5-source-metadata) (and, for the store form,
[§9.3](#93-source-metadata)) specifies: what the source's metadata holds for that node, translated
by [§13](#13-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified` (and, in the store form, a series group's and a file root's):

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"dicom"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"dicom"` | object | optional | `S`, the node's source metadata: a [`DicomRoot`](#type-dicomroot) for a file's root, a file form's or one at `instances/<j>`; a [`DicomStore`](#type-dicomstore) for the store form's root; a [`DicomSeries`](#type-dicomseries) for a series's group; present only when `S` has at least one member |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified` (in this convention, only the store form's `refkv_source`):

| member | type | presence | value |
|---|---|---|---|
| `"dicom"` | object | required | `S`, the node's source metadata, which has at least one member |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the source: of the file for a file's root (the file form's, and the store form's at `instances/<j>`), and of the store, ending in `/`, for the store form's root and series groups |
| `size` | integer | optional | `Z`, the file's size in bytes, after `url`: present for a file's root, the file form's ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)) and the store form's at `instances/<j>`, and absent for the store form's root and series groups, which name the store ([§14](#14-the-sources-bytes)) |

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
source metadata (the store form's `empty` and `ignored` keys, [§14](#14-the-sources-bytes)). The
references to the source's bytes are under it too, as keys that are not nodes
([§14](#14-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§12](#12-images)) | images: the file form's roots, those nested at `instances/<j>` in the store form included, and the store form's series groups but those of the kind `instances` ([§9.3](#93-source-metadata)) |
| `zarr_conventions` | [`Declaration`](#type-declaration) | nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 11. Arrays

Every array's `zarr.json` is the JSON object below, but that the fill value of a `bool` array is
`false` ([§4](#4-output)). The object:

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
| `data_type` | string | required | a Zarr v3 data type, which [§3](#3-the-image) (**Data type**) and [§4.1](#41-the-palette) give |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or boolean | required | `0`, or `false` for `bool` |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json` (an image's is an
[`ImageGroup`](#type-imagegroup), [§12](#12-images)):

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `{}`, or a [`Declaration`](#type-declaration) when the group declares the convention ([§10](#10-attributes)) |

This document names its arrays' types, [`DicomArray`](#type-dicomarray) and
[`DicomPalette`](#type-dicompalette), after this one, by the members it gives (`shape`,
`data_type`, `chunk_grid`'s chunk shape, `fill_value`, `codecs`, `dimension_names` and
`attributes`); the members it does not name are as here.

**Axes.** The image's axes are, in this order: `c` (channel), then the frame axis, `t` (time) or `z`
(space), then `y` and `x` (space). `y` and `x` are always present; [§4](#4-output) says when the
others are (and [§9.2](#92-a-series) where a stack's `z` goes). The palette's axes are `c` and `i`
([§4.1](#41-the-palette)).

**Codecs.** `codecs` is built from these, in the order of their step: at most one codec of each
step, and always one of step 3.

| step | codec | when |
|---|---|---|
| 1 | `{"name": "transpose", "configuration": {"order": [...]}}` | a chunk's bytes hold the channel axis last ("interleaved"). `order` lists the array's axis indices in stored order: every axis except `c` in array order, then `c` |
| 3 | `{"name": "bytes"}` (no `configuration`) | a 1-byte data type |
| 3 | `{"name": "bytes", "configuration": {"endian": "little"}}`, or `"big"` | a larger data type |
| 3 | `{"name": "packbits", "configuration": {"padding_encoding": "none"}}` | zarr-extensions' bit packing of a `bool` array, one bit a value ([§3](#3-the-image), **Packed bits**), not TIFF's run-length PackBits |
| 3 | `{"name": "imagecodecs_jpeg2k"}` | JPEG 2000: one codestream per chunk, decoding to the chunk's `[y, x]`, or, when interleaved, to `[y, x, c]`, after which `transpose` applies |
| 3 | `{"name": "imagecodecs_htj2k"}`, with the configuration `{"planar": false}` for 3 samples | HTJ2K: one codestream per chunk, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 ([§4](#4-output)) |
| 3 | `{"name": "imagecodecs_jpeg"}` | JPEG: one complete JPEG stream per chunk, ISO/IEC 10918-1 with the JFIF/Adobe color conventions, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 |
| 3 | `{"name": "imagecodecs_ljpeg"}` | lossless JPEG: one complete JPEG stream per chunk, ISO/IEC 10918-1's lossless process (SOF3, predictors 1 to 7), its samples stored without a color transform, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 |
| 3 | `{"name": "imagecodecs_jpegls"}` | JPEG-LS: one stream per chunk, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 ([§4](#4-output)) |
| 3 | `{"name": "imagecodecs_dicomrle", "configuration": {"dtype": D}}` | DICOM RLE: one RLE frame per chunk, decoding to its samples planar, `D` the data type as NumPy writes it, little endian (`"<u2"`, `"\|u1"`, [§4](#4-output)) |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own, imagecodecs-zarr's, or the zarr-extensions registry's. This table lists
them, one row per codec, by name:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `imagecodecs_dicomrle` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_htj2k` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpeg` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpeg2k` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpegls` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_ljpeg` | imagecodecs-zarr | imagecodecs-zarr |  |
| `packbits` | zarr-extensions | refkv |  |
| `transpose` | zarr-python | zarr-python |  |

refkv's Python package provides `packbits` to zarr-python through the `zarr.codecs` entry points,
and the `images` extra installs imagecodecs-zarr.

JPEG 2000 decoding follows OpenJPEG, as imagecodecs does: a 3-component codestream whose first
component is at full resolution and whose other two are subsampled holds YCbCr, and decodes to
RGB.

## 12. Images

An image (the root of the file form, and each series's group of the store form but those of the
kind `instances`, [§9.3](#93-source-metadata)) is a group whose `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M}}`, where `M` is the OME-NGFF 0.5
object below. The image's other attributes are those of [§10](#10-attributes) (the convention's
declaration and property), and no other member is allowed. `M` is:

```json
{
  "version": "0.5",
  "multiscales": [{
    "axes": [{"name": "y", "type": "space", "unit": "millimeter"}, ...],
    "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [...]}]}]
  }],
  "omero": {"channels": [...]}
}
```

Its types, from the group's document down:

<a id="type-imagegroup"></a>**`ImageGroup`**, an image's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `ome`, an [`OmeImage`](#type-omeimage), and the members of a [`Declaration`](#type-declaration): every image declares the convention |

<a id="type-omeimage"></a>**`OmeImage`**, `M`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`Multiscale`](#type-multiscale) | required | one multiscale |
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`: always in the file form ([§4](#4-output), **omero**); in the store form, the first file's ([§9.2](#92-a-series)) |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's arrays, in their order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | the pyramid levels, full resolution first: the one level of a file, a store form's pyramid's levels ([§9.2](#92-a-series)) |

The image has no name ([§4](#4-output)), so `Multiscale` has no `name`.

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"c"`, `"t"`, `"z"`, `"y"` or `"x"` (**Axes**, [§11](#11-arrays)) |
| `type` | string | required | `"time"` for `t`, `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | an OME-NGFF unit, `millimeter` or `second`, only when [§4](#4-output) (**Scale and units**) or [§9.2](#92-a-series) gives one |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"`, `"1"`, ... in order |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale) alone: the image has no translation ([§4](#4-output)) |

<a id="type-scale"></a>**`Scale`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"scale"` |
| `scale` | array of number | required | one number per axis |

<a id="type-omero"></a>**`Omero`**:

| member | type | presence | value |
|---|---|---|---|
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per channel, each a [`DicomChannel`](#type-dicomchannel) ([§4](#4-output)) |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present when the convention gives the channel a window: in this convention, always ([§4](#4-output)) |

This convention gives a channel one member of its own after these, `inverted`
([`DicomChannel`](#type-dicomchannel)).

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

## 13. Source metadata as JSON

[§5](#5-source-metadata) lists, for each node, the source's fields and how each becomes a member of
`S`. Unless it says otherwise:

- **Names.** A field's member is named as DICOM's own specification names the field, and members
  appear in the order the section lists them. A field the source does not have is absent (not
  `null`). The order of an object's members is not significant: producers compare JSON values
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
exactly. Where the convention reads an integer from decimal text, it reads it within the range
DICOM declares for the value (as DICOM declares an `IS` value's, [§5.2](#52-the-datasets-as-json)),
or, where DICOM declares none, within a range the convention sets and says: an integer outside that
range is no value of the format, and the convention reads it as it reads text that is not a number.
An integer of the source's binary fields is within its field's width.

These rules apply to values the convention translates from the source's bytes; it copies no JSON
document of the source.

## 14. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by DICOM's own
specification. Which entries hold them depends on the input
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§1.4](../../spec/zarrify.md#14-store-inputs)):

- **A file.** The entry `refkv_source/file` is a reference whose single range is `(0, 0, Z)`, the
  whole file, `Z` its size, and the root's [`Source`](#type-source) has the member `size`, `Z`.
  There is no such entry when `Z` is 0.
- **A store**, of the store form ([§9](#9-the-store-form)). Every object whose size `s` is not 0,
  and that no other entry of the hierarchy references whole (by a range of that object from 0, of
  `s` bytes, as an instance's `refkv_source/file` does, [§9.3](#93-source-metadata)), is the entry
  `refkv_source/objects/<k>`, `k` its key escaped (below), a reference whose single range is the
  whole object. The keys of the objects of size 0 are the member `empty` of `refkv_source`'s source
  metadata ([§10](#10-attributes)), and the keys the listing ignores and records
  ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) its member `ignored`, each in ascending
  order of their UTF-8 bytes, and each present only when it is not empty. So every object of the
  store is referenced whole, in one range, by an entry, or named in `empty`, and the listing is
  recovered from the hierarchy.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node ([§10](#10-attributes)), present when it has source metadata: at least its `empty` or `ignored` member when either is present |
| `refkv_source/file` | object | the reference `(0, 0, Z)` | a file's bytes, whole; present when `Z` is not 0 |
| `refkv_source/objects/<k>` | object | the reference `(i, 0, s)`, `i` the object's source | an object of the store that no other entry references whole, and whose size `s` is not 0 |

**Escaping.** A last segment that a Zarr reader would take for a node's document does not end a key
under `refkv_source/objects/`: when the last segment of `k` is `zarr.json`, `.zarray` or `.zgroup`
followed by any number (zero included) of `~`, one `~` is appended to it. So `zarr.json` is kept at
`refkv_source/objects/zarr.json~`, `a/.zgroup` at `refkv_source/objects/a/.zgroup~`, and
`zarr.json~` at `refkv_source/objects/zarr.json~~`. The escape is one to one: a key whose last
segment is one of these names followed by at least one `~` is the object's key with one `~`
removed, and every other key is the object's. No Zarr v3 or Zarr v2 reader then opens a node under
`refkv_source/objects/`, and none opens one at `refkv_source/file`.

**Checking the source** (informative). The source an archive references may change after it is made:
a file re-published under one name, an object of a store replaced. The source table pins each of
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
refkv's `refkv.build.read_source`, which re-parses a file input for what the convention does not
present, compares the file's size with the one the root records. To detect such a replacement, make
the archive with checksums.

These entries are references, not nodes. A node of the presented hierarchy at `refkv_source` or
below it rejects the input, as [§9.3](#93-source-metadata) says of a series whose path would be one.
