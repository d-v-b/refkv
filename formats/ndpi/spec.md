# NDPI

The Zarr layout of a Hamamatsu NDPI slide. NDPI is a variant of TIFF; this convention builds on the
[TIFF convention](../tiff/spec.md). The rules every refkv convention may follow that this one follows
are stated for it in [Part 3](#part-3-the-conventions-general-rules).
How refkv produces this layout as a reference store is the NDPI profile,
[Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `6cac71ef-dbb2-4acd-b60c-00389aa4238a` ·
Schema: [schema.json](schema.json)

Changes: [changes/ndpi/](changes/), one file per change.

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

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`ImageGroup`](#type-imagegroup) | the root: the image ([§4](#4-the-image)) |
| `zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | `M`: one multiscale, without a name, with the axes `c`, `y`, `x`, or `c`, `z`, `y`, `x` with focal planes ([§3](#3-levels)), one level per array with the scale and translation of [§4](#4-the-image); `omero` one [`OmeroChannel`](#type-omerochannel) per sample, as [§4](#4-the-image) says |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"ndpi"`, `version` the convention's version, `source.url` the file's URL, `source.size` its size |
| `zarr.json#/attributes/refkv_zarrified/ndpi` | attribute | [`NdpiRoot`](#type-ndpiroot) | the root's source metadata ([§5](#5-source-metadata)), when `S` is not empty: the first image has one of the acquisition tags, with a value, a level has more than one plane, or an image is left out |
| `<L>/zarr.json` | array | [`NdpiArray`](#type-ndpiarray) | level `L` ([§3](#3-levels), [§4](#4-the-image)) |
| `<L>/c/0/<u>/<v>`, or `<L>/c/0/<k>/<u>/<v>` with focal planes | chunk | [`NdpiStripChunk`](#type-ndpistripchunk), [`NdpiMcuChunk`](#type-ndpimcuchunk) or [`NdpiJpegXrChunk`](#type-ndpijpegxrchunk) | the chunks of level `L` ([§4](#4-the-image)), of its plane `k`: of a JPEG image without McuStarts, its one chunk (`u` and `v` 0), an `NdpiStripChunk`; of a JPEG image with McuStarts, chunk `(u, v)`, an `NdpiMcuChunk`; of a JPEG XR image, each tile whose byte count is above 0, or its one strip, an `NdpiJpegXrChunk` ([§7](#7-ndpi-profile)) |
| `refkv_source/file` | object | [the reference `(0, 0, Z)`](#table-source) | the file's bytes, whole, `Z` its size; present when `Z` is not 0 ([§13](#13-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<L>` | the level's index, from 0, in decimal |
| `<k>` | the plane's index along `z`, from 0, in decimal |
| `<u>`, `<v>` | the chunk's row and column, in decimal |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)); `refkv_source` has no source metadata. The
root has a source metadata member when `S` of [§5](#5-source-metadata) is not empty. Its CMO is:

```json
{
  "uuid": "6cac71ef-dbb2-4acd-b60c-00389aa4238a",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/ndpi/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/ndpi/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a NDPI source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO, with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"6cac71ef-dbb2-4acd-b60c-00389aa4238a"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/ndpi/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-ndpi-v<N>/formats/ndpi/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/ndpi/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-ndpi-v<N>/formats/ndpi/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a NDPI source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, and what the URLs of each name, are those of
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**.

## 2. The source

An NDPI file is a little-endian classic TIFF (magic 42) whose IFDs have
64-bit offsets ([§7](#7-ndpi-profile)
says how they are read). Its **IFDs** are those of its main chain, in
order. Of duplicate tags in an IFD, the first is used.

The layout uses these tags, besides ImageWidth (256), ImageLength (257), BitsPerSample (258), Compression (259), PhotometricInterpretation (262) and SamplesPerPixel (277), whose defaults are the [TIFF convention's](../tiff/spec.md#2-the-source); field types and counts are as the profile checks them:

| tag | name | kind | type | default |
|---|---|---|---|---|
| 273, 279 | StripOffsets, StripByteCounts | scalar | integer | absent |
| 322, 323 | TileWidth, TileLength | scalar | integer | absent |
| 324, 325 | TileOffsets, TileByteCounts | array | integer | absent |
| 282, 283 | XResolution, YResolution | scalar | RATIONAL (5) | absent |
| 296 | ResolutionUnit | scalar | integer | none |
| 65420 | NDPI format flag | scalar | integer | required |
| 65421 | Magnification | scalar | FLOAT (11) or DOUBLE (12) | required |
| 65422, 65423 | X, YOffsetFromSlideCenter | scalar | SHORT, LONG, SSHORT, SLONG (3, 4, 8, 9) | absent |
| 65426 | McuStarts | array | integer | absent |
| 65432 | McuStartsHighBytes | array | integer | absent |
| 65324, 65325 | OffsetHighBytes, ByteCountHighBytes | array | integer | absent |

The **acquisition tags** are read too, but are not checked like the table's: each is read
only when its field type is the one given and its value lies within the file, whatever its
length: its bytes count towards the run's `bytes_read`
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)) like any other read. Otherwise it is
treated as absent. They never
reject the input. The names are tifffile's; the meanings are Bio-Formats'.

| tag | name | field type | what |
|---|---|---|---|
| 65434 | Fluorescence | ASCII (2) | the fluorescence filter set's name (`TxRed`) |
| 65451 | Wavelength | FLOAT (11) or DOUBLE (12) | the emission wavelength, in nanometres |
| 65454 | ExposureTime | SHORT or LONG (3, 4) | the exposure time, in microseconds |

(Tag 65433 is in fluorescence and brightfield files alike, with no known meaning. It is kept
in the file's bytes, like every other tag.)

An image's **focal offset** is tag 65424, ZOffsetFromSlideCenter, in nanometers, signed: its first
value, when its field type is SHORT, LONG, SSHORT or SLONG (3, 4, 8, 9), it lies within the file, and
it is at most 2^53 − 1 from 0. Otherwise the image has none. Like the acquisition tags it never
rejects the input, and it is read only when two images have one Magnification ([§3](#3-levels)).
[Hamamatsu's description of the format](https://nanozoomer.hamamatsu.com/us/en/SDK-API/Our-file-format.html)
lists it as Physical Z, an SLONG, the focus position in nanometers, and says that each focal plane has
its own pyramid levels. The name is
[tifffile's](https://github.com/cgohlke/tifffile/blob/master/tifffile/tifffile.py), which reads it as
nanometers too; [OpenSlide's notes on the format](https://openslide.org/formats/hamamatsu/) say
"Seemingly the Z offset from the center focal plane (in nm?)". In the public slides read for this,
every level has it as one SLONG: 0 in those of one plane, and −100, 0 and 100 in the 3 planes of each of
the 7 levels of SR1274-908A.ndpi of
[OME's sample images](https://downloads.openmicroscopy.org/images/Hamamatsu-NDPI/imagesc-86248/).


## 3. Levels

**Images.** The **images** are the main-chain IFDs whose Magnification is
positive, in chain order. Each MUST be one of two kinds, and every image
MUST have the Compression of the first:
- a **JPEG image**: Compression 7, PhotometricInterpretation 6,
  SamplesPerPixel 3, BitsPerSample 8 and one strip (StripOffsets and
  StripByteCounts of one value each), which MUST lie within the file and be
  at least 4 bytes long (a JPEG stream's SOI and EOI). This is the
  brightfield slide.
- a **JPEG XR image**: Compression 22610, which Hamamatsu uses for JPEG XR
  (ITU-T T.832 with its container) and tifffile names `JPEGXR_NDPI`. Its
  image is **tiled** (TileWidth and TileLength of at least 1, and
  TileOffsets and TileByteCounts) or in **one strip**, as a JPEG image's,
  and every tile or the strip is one JPEG XR stream.

Other IFDs (the macro image, the slide map) are ignored.

**Levels.** The images of one Magnification are one **level**, the levels in
the order of their Magnifications' first images. A level is called JPEG or
JPEG XR as its images are, and its size is its Magnification's first image's.
That image MUST be strictly smaller in both width and length than the first
image of the Magnification before. A JPEG image without McuStarts whose
strip's frame cannot be given the image's size ([§4](#4-the-image), **Chunks
of a JPEG level**) is left out; when it is the first image of all, the input is
rejected.

**Focal planes.** A level's **planes** are the images that can be one array
along `z`, by ascending focal offset ([§2](#2-the-source)). Scanners write
a slide's focal planes as images of one Magnification: SR1274-908A.ndpi has
all the levels of one plane, then all those of the next. Each other image is
**left out**, for the first of these reasons, in chain order:

| reason | the image |
|---|---|
| `frame` | is a JPEG image whose strip's frame cannot be given its size |
| `size` | has another size than the level's |
| `chunks` | is not cut as the level's first image that is not left out for the reasons above: with or without McuStarts, with another restart interval or MCU size, or with other tiles |
| `no_offset` | has no focal offset, and another image still in the level has one. When none has, the first is the level's one plane |
| `duplicate` | has the focal offset of an image before it in the chain |
| `offsets` | is in a level whose planes' offsets are not those kept (below) |

**The `z` axis.** When no level has more than one plane, there is no `z` axis
and no offset is compared: the levels are as they are, whatever their offsets.
Otherwise every level of the hierarchy MUST have the same offsets, or `z` would
not be one axis of the multiscale. A level is kept whole or left out whole, so
the offsets kept are those that lose the least: for each list of offsets that
some level's planes have, add the pixels (`width × length × planes`) of the
levels with exactly that list; the largest sum is kept, and of equal sums, that
of the earliest level. The other levels are left out, each plane with the reason
`offsets`.

A coarse level commonly has fewer planes than the finer ones, or just one. This
keeps every plane of the finer levels and leaves such a level out. Dropping the
axis instead would keep one plane of each level, and rejecting the input would
keep none. What is left out stays in the source metadata
([§5](#5-source-metadata)), and its bytes at `refkv_source/file`, so nothing is lost. The
multiscale stays valid: its levels have one set of axes, the same length along
`z`, and strictly decreasing sizes. When the hierarchy's offsets are one, it has
no `z` axis either.

**Pixels.** The array has axes `c`, `y`, `x`, or `c`, `z`, `y`, `x` when more
than one offset is kept. `z` comes after `c`, as OME-Zarr orders its axes.
- A JPEG level has data type `uint8`, 3 samples, and codecs `transpose`
  and `imagecodecs_jpeg` ([§9](#9-arrays)).
- A JPEG XR level's data type and samples are its streams', which the
  stream header's **pixel format** gives (the GUID of its `PixelFormat`
  entry, [§7](#7-ndpi-profile)): Gray8 (`…08`) is `uint8` with 1 sample,
  Gray16 (`…0B`) `uint16` with 1, 24bppBGR (`…0C`) and 24bppRGB (`…0D`)
  `uint8` with 3, and 48bppRGB (`…15`) `uint16` with 3. Any other pixel
  format is rejected. Its codecs are `transpose` (with 3 samples only) and
  `imagecodecs_jpegxr` (as the
  [CZI convention §3.1](../czi/spec.md#31-pixel-types-and-codecs) defines it),
  which decodes the samples in R, G, B order.

**The tags are not the pixels.** A JPEG XR level's PhotometricInterpretation,
SamplesPerPixel and BitsPerSample are not read for the layout. Hamamatsu
writes 6, 3 and 8, 8, 8 whatever the streams hold: in a fluorescence slide,
every level says 8-bit YCbCr with 3 samples, and every stream is 16-bit
grayscale. Where the stream header and these tags disagree, the stream
header decides, because a decoder gives what the stream holds. The tags are
kept, as they are, in the file's bytes ([§13](#13-the-sources-bytes)), and their
disagreement never rejects the input. (tifffile and Bio-Formats take a CaptureMode,
tag 65441, above 6 to mean 16-bit grayscale. The stream header says that
too, and it also says what every other pixel format is.)

The pixel format is read from one stream of each JPEG XR image, its **first
stream**: the strip, or the first tile whose byte count is above 0. Every
image MUST have one, every image's MUST have the pixel format of the first
image's, and its width and height MUST be its chunk's
([§4](#4-the-image)). Otherwise the input is rejected. The image's other
streams are not read, so a stream that differs from the first is not found
here: what its chunk decodes to is then the decoder's.


## 4. The image

The hierarchy is one image at the root ([§10](#10-images)),
without a name, with one array per level at path `"<level>"`.

<a id="type-ndpiarray"></a>**`NdpiArray`**, a level's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[s, H, W]`, or `[s, n, H, W]` with `n` planes: `s` the level's samples (3 for a JPEG level, the pixel format's for a JPEG XR level), the level's ImageLength `H` and ImageWidth `W` |
| `data_type` | string | required | `"uint8"` for a JPEG level; the pixel format's, `"uint8"` or `"uint16"`, for a JPEG XR level ([§3](#3-levels)) |
| `chunk_grid` | object | required | regular, its chunk shape, for a JPEG level, `[3, H, W]` without McuStarts and `[3, b × mh, a × R × mw]` with McuStarts (**Chunks of a JPEG level**, below); for a JPEG XR level, `[s, TileLength, TileWidth]` when tiled and `[s, H, W]` in one strip (**Chunks of a JPEG XR level**, below); with `n` planes, the same with a 1 after `s`: a chunk holds one plane |
| `codecs` | array of object | required | `transpose` with `order` `[1, 2, 0]`, or `[1, 2, 3, 0]` with `n` planes (with 3 samples only, for a JPEG XR level), then `imagecodecs_jpeg` for a JPEG level or `imagecodecs_jpegxr` for a JPEG XR level ([§3](#3-levels)) |
| `dimension_names` | array of string | required | `["c", "y", "x"]`, or `["c", "z", "y", "x"]` with `n` planes ([§3](#3-levels)) |
| `attributes` | object | required | `{}` |

**Scale.** `W0` and `H0` are the first image's, whether or not it is left out, and these tags
are its too. With XResolution `rx` and a ResolutionUnit tag of 3
(centimeter), let `p = 10000 / rx`; of 2 (inch), `p = 25400 / rx`. If `p`
is less than 25.4, `x` has unit `micrometer` and the first image's scale is `p`;
otherwise, and without a ResolutionUnit tag, no unit and scale 1, as in the
TIFF convention [§4.4](../tiff/spec.md#44-arrays). `y` likewise from YResolution.
Level `L`'s scale is the first image's times `(W0 / WL)` (x) or `(H0 / HL)` (y), as
in [the TIFF convention §4.4](../tiff/spec.md#44-arrays).

`z`, the same at every level, has unit `micrometer` and scale `d / 1000` when the offsets are evenly
spaced, `d` nanometers apart. (Exactly: the integers' differences are all `d`.) Otherwise it has no
unit and scale 1, since no scale can say where the planes are. The offsets are in the source metadata
either way ([§5](#5-source-metadata)).

**Position.** When `x` and `y` have units and the first image's IFD has
XOffsetFromSlideCenter (65422) and YOffsetFromSlideCenter (65423), in
nanometres, the image's centre is at `(X / 1000, Y / 1000)` micrometres,
which gives its translation ([§11](#11-units)).
When `z` has a unit, its translation is the first offset `/ 1000`, the plane at
`z` index 0, and otherwise 0; a translation for `z` alone has 0 for `y` and `x`.

**omero.** `M` has `"omero": {"channels": [...]}` next to `multiscales`,
one object per sample, as in [the TIFF convention §4.4](../tiff/spec.md#44-arrays),
whose member order this follows. Each is `"active": true` with the window of
its data type's whole range (`{"min": 0, "max": 255, "start": 0, "end": 255}`
for `uint8`, 65535 for `uint16`): refkv does not decode JPEG or JPEG XR to
sample one.
- With 3 samples (JPEG streams, and JPEG XR streams of an RGB pixel format,
  which decode to RGB), the samples are labeled `R`, `G` and `B`, with
  colors `FF0000`, `00FF00` and `0000FF`.
- With 1 sample, the channel is labeled with the first image's Fluorescence
  ([§2](#2-the-source)) when it is UTF-8, not empty and at most 256 bytes
  (up to its first NUL), and `C0` otherwise, with color `FFFFFF`.

**Chunks of planes.** Each plane of a level has the chunks of its image as below, at
`<level>/c/0/<k>/<row>/<column>`, for plane `k` along `z`, in the same chunk grid. Each chunk holds one plane.

**Chunks of a JPEG XR level.** Each tile is a chunk, of chunk shape
`[s, TileLength, TileWidth]` (`s` the samples), and the strip of a level in
one strip is the one chunk, the whole image (chunk shape `[s, H, W]`). The
chunk holds the stream as it is. Tile `j`, in row-major order with
`ceil(W / TileWidth)` tiles a row, is chunk `<level>/c/0/<row>/<column>`.
TileOffsets and TileByteCounts MUST each have `ceil(H / TileLength) ×
ceil(W / TileWidth)` values, and a tile whose byte count is 0 has no chunk
(its pixels are the fill value 0). Every other tile MUST lie within the
file. As in TIFF, the tiles at the bottom and right edges are whole tiles,
whose pixels outside the array are not read.

**Chunks of a JPEG level.** A level's strip is a JPEG stream. Without McuStarts, the
level is one chunk, the whole image (chunk shape `[3, H, W]`), which holds
the strip. Its frame header (its first SOF0 segment) should give the size
`W × H`, but some scanners write a frame a row short of the level's
ImageLength: a decoder then gives an image of the frame's size, which is
not the chunk's. So, when the frame's height `h` or width `w` differs from
`H` or `W`, with an MCU of `mw × mh` pixels (8 times the frame's largest
horizontal and vertical sampling factors):
- if `ceil(H / mh) = ceil(h / mh)`, `ceil(W / mw) = ceil(w / mw)`, and `H`
  and `W` are at most 65535, the chunk holds the strip with the frame's
  height and width set to `H` and `W`. The stream encodes whole MCUs, so it
  holds every pixel of that size: rows or columns the frame left out are
  those the encoder padded its last MCU row or column with, and those it
  adds are decoded and dropped;
- otherwise the level is not a level ([§3](#3-levels)).

A strip that has no frame header to read this way (the profile's
[§7](#7-ndpi-profile)) is held as it is. With McuStarts, the strip is a sequence of restart
**intervals**, each `R` MCUs of `mw × mh` pixels wide and one MCU tall, in
row-major order, `q` per row and `r` rows (the profile defines them from
the strip's JPEG header); a chunk is `a × b` intervals, `a` =
`min(q, max(1, floor(1024 / (R × mw))))` across and `b` down, so the chunk
shape is `[3, b × mh, a × R × mw]`. (`b` is chosen by the profile, as the
largest that keeps every chunk's reference, of every plane, within refkv's limits.) Chunk
`(u, v)` (row `u`, column `v`), at `<level>/c/0/<u>/<v>`, holds a complete
JPEG stream of those intervals, which decodes to the chunk's pixels; at the
image's bottom and right edges, the pixels outside the array are
unspecified. Every chunk is present.

A chunk's stream holds the strip's header with a frame header (SOF0) of its
own size, its intervals, and restart markers and an EOI of its own, so:
- the chunk's width `a × R × mw` and height `b × mh` MUST each be at most
  65535, the largest a frame header holds, else the input is rejected;
- the strip's SOF0 segment, which every chunk replaces, is kept where it
  is: the hierarchy references the whole file at `refkv_source/file` ([§13](#13-the-sources-bytes));
- the strip's own restart markers and final EOI are referenced by no chunk:
  each chunk puts the standard sequence that every valid JPEG stream has.
  The file's bytes, `refkv_source/file`, keep the strip's own, whatever they are.

## 5. Source metadata

The root's source metadata `S` ([§8](#8-attributes))
has, of the first image's IFD, the acquisition tags of [§2](#2-the-source) it has, in
this order, each as [§12](#12-source-metadata-as-json)
translates it; then what [§3](#3-levels) decided of the focal planes.

<a id="type-ndpiroot"></a>**`NdpiRoot`**, the root's source metadata `S`:

| member | type | presence | value |
|---|---|---|---|
| `Fluorescence` | [`Text`](#type-text) | optional | tag 65434: its text value |
| `Wavelength` | [`Float`](#type-float) or `{"bits": H}` | optional | tag 65451: its first value, a float; `{"bits": H}`, its IEEE 754 bits as 8 (FLOAT) or 16 (DOUBLE) lowercase hexadecimal digits, most significant first, for a negative zero or a NaN other than the canonical one, whose bits a JSON number or `"NaN"` does not keep (as [NIfTI's `NiftiBits`](../nifti/spec.md#type-niftibits)) |
| `ExposureTime` | [`Integer`](#type-integer) | optional | tag 65454: its first value, an integer (of an in-line LONG, with its high word, [§7](#7-ndpi-profile)) |
| `FocalOffsets` | array of [`Integer`](#type-integer) | optional | when a level had more than one plane ([§3](#3-levels)): the focal offsets of the planes of each level kept, ascending, in nanometers, one for each index along `z`, whether or not they are evenly spaced; left out when the planes kept have none |
| `LeftOut` | array of [`NdpiLeftOut`](#type-ndpileftout) | optional | when an image is left out ([§3](#3-levels)): each one, in chain order |

<a id="type-ndpileftout"></a>**`NdpiLeftOut`**, an image of positive Magnification that is in no level:

| member | type | presence | value |
|---|---|---|---|
| `ifd` | [`Integer`](#type-integer) | required | its main-chain index `i` |
| `magnification` | [`Float`](#type-float) | required | its Magnification |
| `width`, `height` | [`Integer`](#type-integer) | required | its ImageWidth and ImageLength |
| `reason` | string | required | why, one of the reasons of [§3](#3-levels) |
| `offset` | [`Integer`](#type-integer) | optional | its focal offset ([§2](#2-the-source)), when it has one that was read: focal offsets are read only when two images have one Magnification |

A tag that [§2](#2-the-source) treats as absent, or that has no value, is left out. With none of these, `S` is empty, and the root has no source
metadata member (as for a brightfield slide). Their tags' values, and the images left out, are
also in the file's bytes, in full.

Everything else the file holds is in its bytes, which the hierarchy references at
`refkv_source/file` ([§13](#13-the-sources-bytes)).

## 6. Example

A slide at `https://example.org/slide.ndpi`, the 207,434-byte
`ndpi_levels.ndpi` of refkv's test fixtures: three levels, of which the first
two have McuStarts. The root's property:

```json
{
  "profile": "ndpi",
  "version": 0,
  "source": {
    "url": "https://example.org/slide.ndpi",
    "size": 207434
  }
}
```

# Part 2. The profile

The NDPI profile of [spec/zarrify.md](../../spec/zarrify.md) is [§7](#7-ndpi-profile) of this document. It builds on the TIFF profile ([tiff.md §7](../tiff/spec.md#7-tiff-profile), [tiff.md](../tiff/spec.md#part-2-the-profile)). What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 7. NDPI profile

**Detector** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/ndpi/profile.json](../../formats/ndpi/profile.json), before the TIFF profile's signature): the detection test
below, which reads the entries of the IFD at `V`. A file named as `ndpi`
([spec/zarrify.md §1.7](../../spec/zarrify.md#17-named-inputs-and-layouts)) is rejected by the header checks of
[tiff.md §7.1](../tiff/spec.md#71-reading), or, when the test does not match it, with `not an NDPI file: it is
not a little-endian classic TIFF whose IFD at the u64 at bytes 4 to 11 has tag 65420`.

Hamamatsu NDPI files are little-endian classic TIFFs (magic 42) with a 64-bit
extension and pyramids stored as single JPEG strips (brightfield) or as JPEG XR
tiles or strips (fluorescence, and some brightfield scanners). They are read by [tiff.md §7.1](../tiff/spec.md#71-reading)
([tiff.md](../tiff/spec.md#71-reading)) with the changes below, with the tags of
[the convention §2](#2-the-source) as the
checked tags.

**Detection.** Let `V` be the little-endian `u64` at bytes 4–11 of the
header. The file is NDPI if it is little-endian with magic 42, `16 ≤ V`,
`V + 2 ≤` the file's size, and the IFD at `V`, read as below, has tag 65420
among its first `n` entries (its entry count `n` and the `12 n` bytes of
entries MUST lie within the file for this test; if they do not, the file is
not NDPI). Otherwise the detector does not match, and another profile may (the TIFF profile's
signature, [tiff.md §7](../tiff/spec.md#7-tiff-profile)). The test itself never rejects.

**IFDs.** The main chain starts at `V`. An IFD at `o` is a `u16` entry count
`n`, `n` entries of 12 bytes as in TIFF, then a `u64` next-IFD offset, then
`n` `u32` **high words**, one per entry. An entry's value field is its 4
bytes plus its high word `h`: an out-of-line value is at offset
`low + h × 2^32`, and an inline value of count 1 and type LONG (4) or IFD
(13) is `low + h × 2^32`, but for the **high tables** OffsetHighBytes,
ByteCountHighBytes (**Tiles** below) and McuStartsHighBytes (**Strips**
below), whose values are the 32-bit values they store. Other inline values
ignore `h`. An ASCII value (type 2) of count 1 or more is never in line,
whatever its size: its field is the low 32 bits of its offset, and it is at
`low + h × 2^32`, as Hamamatsu writes it (in Hamamatsu-1.ndpi of the
[OpenSlide test data](https://openslide.cs.cmu.edu/download/openslide-testdata/Hamamatsu/),
tag 65459's `RGB\0` is 4 bytes out of line, past 4 GiB) and as
[tifffile](https://github.com/cgohlke/tifffile) reads NDPI. Only the main
chain is read for the layout: an NDPI's SubIFDs, like the IFDs of its other
pointer tags, are read in this layout for the IR only, and
never reject the input but past the budgets `ndpi.max_depth` and `ndpi.max_tries`
([formats/ndpi/source-model.md](source-model.md#which-ifds)). The limits and checks
of [tiff.md §7.1](../tiff/spec.md#71-reading) apply (its 100000 IFDs being the budget
`ndpi.max_ifds`, its depth 4 `ndpi.max_depth` and its 10000 offsets tried `ndpi.max_tries`, of
[spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)), with these values read ([tiff.md §7.1](../tiff/spec.md#71-reading), **Values read**): the
Magnification of every main-chain IFD, and every tag of the table of each
image ([the convention §3](#3-levels)); of a
scalar tag, its first value, of McuStarts, McuStartsHighBytes,
BitsPerSample, TileOffsets, TileByteCounts, OffsetHighBytes and
ByteCountHighBytes, every value. (A LONG or IFD value of count 1, with its high
word, can exceed 2^53 − 1 too.) The strip header of each JPEG level, and the
first stream's header of each JPEG XR level, are read too, as **Strips** and
**JPEG XR streams** say; so are the first image's acquisition tags ([the convention
§2](#2-the-source)), when of their field types, and, when two images have one
Magnification, every image's focal offset ([the convention §2](#2-the-source)). No other value is read for the layout, so
the other IFDs' tags have only their field types, counts and places
checked.

**Rejection.** The input is rejected when a check fails, and when the
convention gives it no layout: wherever the convention says that the input
is rejected, or that something MUST hold and it does not.

**Strips.** Every image is read and checked as this section says, whether or not it is left out
([the convention §3](#3-levels)). A JPEG image's strip is the JPEG stream `S` = bytes
`[StripOffsets, StripOffsets + StripByteCounts)` of the file, which MUST
lie within the file. StripByteCounts MUST be at least 4, the SOI and EOI
markers of the shortest JPEG stream.

- **Without McuStarts,** the level is one chunk, the whole image (chunk
  shape `[3, H, W]`). Its **frame header** is read from the first bytes of
  `S`: `min(len(S), 1024, M)` of them, then, while the header continues past
  the `n` bytes read and the `k` bytes it needs are at most `len(S)`,
  `min(len(S), M, max(k, 2 × n))` of them, where `M` is the budget
  `ndpi.max_frame_read`, 2^20 (1048576) by default
  ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): a header that
  needs more than `M` bytes, within `S`, refuses the input with a budget error
  naming it (`budget: the JPEG frame header of the NDPI strip at <offset>
  continues past the 1048576 bytes read for it (limit "ndpi.max_frame_read")`
  at the default). The frame
  header is the first SOF0 (`C0`) segment when `S` starts with SOI
  (`FF D8`), then, after any `FF` fill bytes, each marker `FF xx` has a
  2-byte length of at least 2, every segment before the SOF0 is one of
  DQT, DHT, DAC, JPG, DRI, DNL, DHP, EXP, APPn, JPGn or COM (`xx` = `C4`,
  `C8`, `CC`, `DB` to `DF`, `E0` to `FD`, `FE`), and the SOF0 segment is
  `10 + 3 × Nf` bytes long with `Nf ≥ 1` components and sampling factors
  whose largest horizontal and vertical are above 0. Otherwise (another
  marker first, such as SOS or another SOFn; a header past `len(S)` bytes; a
  malformed segment) the strip has no frame header to read, and the chunk
  is the single range of `S`: this reading rejects the input only past the budget. With a frame header of the level's
  size, the chunk is the single range of `S` too. With one of another size
  ([the convention §4](#4-the-image), **Chunks of a JPEG level**), when the level's size
  needs the same MCU rows and columns, the chunk is three parts: the range
  of `S` up to the frame's height field (its SOF0 segment's bytes 5 and
  6), a literal of 4 bytes, `H` and `W` as big-endian `u16`, and the range
  of `S` after the frame's width field. Otherwise the image is left out
  ([the convention §3](#3-levels)), and when it is the first image the input is
  rejected.
- **With McuStarts,** let `M[i]` be its values, plus `McuStartsHighBytes[i]
  × 2^32` when that tag is present (it MUST then have as many values); they
  are offsets in `S`. McuStarts of one value in line, of type LONG, already
  has its high bits from its entry's high word (**IFDs** above): its
  McuStartsHighBytes, when present, MUST hold that word, and is not added to
  it. `S`'s **header** is its first `M[0]` bytes: a JPEG SOI,
  then marker segments up to and including SOS, which MUST end exactly at
  `M[0]`. The header MUST have exactly one SOF0 (`FF C0`) segment and a DRI
  (`FF DD`) segment with restart interval `R > 0` (in MCUs). The SOF0
  segment's sampling factors give the MCU size `mw × mh`: 8 times the largest
  horizontal and vertical factors. The strip is then a sequence of
  **intervals**, each `R` MCUs wide and one MCU tall, in row-major order:
  `q = ceil(W / (R × mw))` per row and `r = ceil(H / mh)` rows, and McuStarts
  MUST have `q × r` values, increasing, with `M[q × r − 1] < len(S)`.
  Interval `i` is the bytes `[M[i], M[i + 1] − 2)` of `S` (`[M[i], len(S) −
  2)` for the last), dropping the 2-byte restart marker or EOI after it; each
  MUST be non-empty.

<a id="type-ndpistripchunk"></a>**`NdpiStripChunk`**, the chunk `<level>/c/0/0/0` of a level
without McuStarts, with `o` its StripOffsets, `m` its StripByteCounts and `f` the offset in
`S` of its frame's height field:

| part | range | presence | value |
|---|---|---|---|
| the strip | source range `(0, o, m)` | optional | with no frame header to read, or one of the level's size: all of `S`, the chunk's one range |
| the strip up to the height | source range `(0, o, f)` | optional | with a frame header of another size whose MCU rows and columns the level's size needs: `S` up to the frame's height field (its SOF0 segment's bytes 5 and 6) |
| the level's size | literal range | optional | likewise: 4 bytes, `H` and `W` as big-endian `u16` |
| the rest of the strip | source range `(0, o + f + 4, m − f − 4)` | optional | likewise: `S` after the frame's width field |

**Chunks of a strip with McuStarts.** A chunk is `a × b` intervals: `a` =
`min(q, max(1, floor(1024 / (R × mw))))` intervals across and `b` intervals
down, so the chunk shape is `[3, b × mh, a × R × mw]`. `a × R × mw` MUST be
at most 65535. The 2 bytes of `S` before `M[i]` (for `i ≥ 1`) and its last
2 bytes, its restart markers and EOI, are not referenced: the chunks put
their own, the standard sequence `FF D0 + (t mod 8)` and `FF D9`, and the
file's bytes, `refkv_source/file`, keep the strip's ([§13](#13-the-sources-bytes)).
`b` is the largest
number from 1 to `min(r, floor(1024 / mh))` (at least 1) for which every
chunk's payload is at most 65519 bytes ([§1.2](../../spec/zarrify.md#12-input)); `b × mh` MUST be at most
65535 (it always is, since `mh ≤ 120`). A level's planes have one chunk grid, so with more than one
image of a Magnification, a level's `b` is the largest, at most each of its planes' own, for which every chunk
of every plane is at most that, and the input is rejected when none is. Chunk `(u, v)` (row `u`,
column `v`) is the JPEG stream [`NdpiMcuChunk`](#type-ndpimcuchunk), whose pieces its table
numbers.

<a id="type-ndpimcuchunk"></a>**`NdpiMcuChunk`**, chunk `(u, v)` of a level with McuStarts, `o`
its StripOffsets:

| part | range | presence | value |
|---|---|---|---|
| 1. the header up to its SOF0 segment | source range `(d1, 0, n1)`, the whole data source `d1` holding piece 1, of `n1` bytes | required | a shared byte string ([§1.2](../../spec/zarrify.md#12-input)): a range of the data source that holds it, the whole source (**Data sources** below) |
| 2. the SOF0 segment | literal range | required | the header's, with its height set to `b × mh` and its width to `a × R × mw` |
| 3. the rest of the header after the SOF0 segment | source range `(d3, 0, n3)`, the whole data source `d3` holding piece 3, of `n3` bytes | required | a shared byte string: a range of the data source that holds it, the whole source |
| 4. the intervals | source ranges `(0, o + M[i], l)` and literal ranges | required | for `y` from 0 to `b − 1` and, within it, `x` from 0 to `a − 1`: the interval at row `min(u × b + y, r − 1)` and column `min(v × a + x, q − 1)` (a range of the file: interval `i`'s `l` bytes), followed, except after the last, by the literal restart marker `FF D0 + (t mod 8)`, where `t` counts the intervals placed so far from 0 |
| 5. the EOI | literal range | required | `FF D9` |

Clamping repeats the last row or column of intervals in the chunks at the
image's bottom and right edges; those pixels lie outside the array and are
not read. (Every interval decodes on its own after a restart marker.)
Chunk keys are `<level>/c/0/<u>/<v>`, with `<k>/` before `<u>` when there is a `z` axis. The
data sources are numbered by [§1.2](../../spec/zarrify.md#12-input)'s order of first use, over the references
in the order of their keys. An image left out has no references, so adds no data source.

**Data sources.** Pieces 1 and 3 are the same in every chunk of a level,
and are held once, in data sources, so that reading a chunk reads only its
intervals from the file. They sit at the start of the strip, far from most
intervals, so as ranges of the file they would cost a reader a separate
request per chunk. By [§1.2](../../spec/zarrify.md#12-input)'s order of first use, the pieces 1 and 3 of the
McuStarts level whose chunk key sorts first are sources 1 and 2; another level adds a source only
for a piece whose bytes differ from every earlier one, as does another plane. (In CMU-1.ndpi every level
shares piece 1, its quantization and Huffman tables, and piece 3, DRI and
SOS, differs by its restart interval.) Both are JPEG markers and tables, not
pixel data ([§1.2](../../spec/zarrify.md#12-input), **Structure only**).

**Tiles.** A JPEG XR level's tile `j` is at offset `TileOffsets[j] +
OffsetHighBytes[j] × 2^32` and is `TileByteCounts[j] + ByteCountHighBytes[j]
× 2^32` bytes long, each high table counting as 0s when absent. A high table's values are the
32-bit values it stores: one value in line is its 4 bytes, without its entry's high word.
A high table that is present MUST have as many values as TileOffsets. A table of one value
in line, of type LONG, already has its high bits from its entry's high word
(**IFDs** above): its high table, when present, MUST hold that word, and is
not added to it. (TileOffsets, a LONG
array, holds only offsets below 2^32, so Hamamatsu writes the high tables
with it; in a file of less than 4 GiB they are 0s.) The sums are
what the layout and the source model's `tiles` use
([formats/ndpi/source-model.md](source-model.md#elements)), for every IFD whose tile tables and high tables are
read.

**JPEG XR streams.** A JPEG XR level's first stream ([the convention
§3](#3-levels)) is the bytes `S` of its strip, or of its first tile whose
byte count is above 0. Its **header** is read from the first bytes of `S`:
`min(len(S), 1024, M)` of them, then, while the header continues past the `n`
bytes read and the `k` bytes it needs are at most `c = min(len(S), M)`,
`min(c, max(k, 2 × n))` of them, where `M` is the budget `ndpi.max_stream_read`, 2^16 (65536) by
default ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)). The header is the container of
[the CZI profile §7.4](../czi/spec.md#74-codec-headers), **JPEG XR**: `S` starts
with `49 49 BC 01`, the `u32` at byte 4 is the offset of the image
directory, and of its first entries with tags `BC01` (PixelFormat),
`BC80` (ImageWidth) and `BC81` (ImageHeight) all are present, PixelFormat
of type 1 and count 16 (its offset giving the 16-byte GUID), and the sizes
of type 3 or 4, count 1 and at least 1. The pixel format is the GUID: the
common prefix `24 C3 DD 6F 03 4E FE 4B B1 85 3D 77 76 8D C9` and the last
byte of [the convention §3](#3-levels). The input is rejected when a level
has no first stream, when the header is not there to read (another start, a
missing or malformed entry, or bytes past `len(S)`), when its pixel format is
another, or is not the first image's, and when its ImageWidth and ImageHeight are not
TileWidth and TileLength (tiled) or `W` and `H` (one strip). A header that continues past `c`
bytes, within `S`, refuses the input with a budget error naming `ndpi.max_stream_read`, stating it
(`budget: an NDPI level's JPEG XR stream's container header continues past the 65536 bytes read for
it (limit "ndpi.max_stream_read")` at the default).

**Chunks of a JPEG XR level.** Chunk `<level>/c/0/<row>/<column>` (with `<k>/` before `<row>` when
there is a `z` axis) is the single range of tile `j = row × ceil(W / TileWidth) + column`, or, for a level
in one strip, `<level>/c/0/0/0` the single range of `S`. A tile of byte count
0 has no reference.

<a id="type-ndpijpegxrchunk"></a>**`NdpiJpegXrChunk`**, a chunk of a JPEG XR level, its stream
as it is:

| part | range | presence | value |
|---|---|---|---|
| the stream | source range `(0, t, n)` | required | of a tiled level, tile `j`: `t` and `n` its offset and length (**Tiles**, above), `n` above 0; of a level in one strip, the strip: `S`, `t` its offset and `n` its length |

### 7.1 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the file, for a projection to read with the IR and its
stored arrays ([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). Its JSON Schema is
[ndpi/description.json](description.json). It holds none of an output's decisions: which images
are levels and planes ([§3](#3-levels)), the chunk grids, the data type, the scales and position
([§4](#4-the-image)) and the root's source metadata ([§5](#5-source-metadata)) are the projection's.
It is a JSON object with `byte_order` (`little`), `bigtiff` (false), `size` (the file's) and `ifds`,
the main chain's IFDs, each:

| member | value |
|---|---|
| `offset`, `element` | its offset, and its IR element (`ifds/<i>`, [formats/ndpi/source-model.md](source-model.md#elements)) |
| `tags` | each tag of [§2](#2-the-source)'s table it has, by its number: `type`, `count`, and `value`, the values the profile reads (a scalar's first, an array's every value; an in-line LONG of count 1 with its high word, but the high tables' own values), integers as a list, floats as numbers ([§12](#12-source-metadata-as-json)), rationals as `[numerator, denominator]` pairs |
| `tiles` | the IR's struct of its tiles, or null |

An IFD whose Magnification is above 0, an image, also has:

| member | value |
|---|---|
| `tile_tables` | TileOffsets and TileByteCounts, each value with its high table's times 2^32 (`offsets`, `byte_counts`), and `high_tables_fit`, whether the high tables are as long as the tables and an in-line one holds its entry's high word; null without both tables |
| `mcu_starts` | McuStarts, with McuStartsHighBytes times 2^32 where `high_added` (`starts`); `same_length`, whether McuStartsHighBytes is absent or as long; `high_word`, whether it holds an in-line McuStarts' high word; null without McuStarts |
| `elements` | the IR's elements of McuStarts and McuStartsHighBytes: each `value`, `type` and `high` (its high word's element, where its value has it), or null |
| `focal_offset` | tag 65424's first value in nanometers, where of its field types, within the file and at most 2^53 - 1 from 0; else null |
| `acquisition` | its acquisition tags as [§5](#5-source-metadata) writes them, by name |
| `jpegxr` | of a JPEG XR image: `first`, its first stream's `[offset, length]` (its strip, or its first tile of a byte or more), and `header`, its `pixel_format` (hexadecimal), `width` and `height`, or null where it does not read (**JPEG XR streams**) |
| `jpeg_header` | of a JPEG strip McuStarts locates: its bytes before the first interval, in base64, or null where outside the strip or the file |
| `jpeg_frame` | of a JPEG strip without McuStarts: its frame header's `at`, `height`, `width`, `mcu_width` and `mcu_height`, or null where none is found |

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 8. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's NDPI profile writes. In an output a plugin wrote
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
{"profile": "ndpi", "version": N, "source": {"url": "<U>", "size": Z}, "ndpi": S}
```

`N` is the convention's version, and `S` is the root's **source metadata**, an object whose
content [§5](#5-source-metadata) specifies: what the source's header holds for the root, translated by [§12](#12-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"ndpi"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"ndpi"` | object | optional | `S`, the root's source metadata, an [`NdpiRoot`](#type-ndpiroot); present only when `S` has at least one member |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the file |
| `size` | integer | optional | `Z`, the file's size in bytes, after `url`: present for a file input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§13](#13-the-sources-bytes)), which this convention's input always is |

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
([§13](#13-the-sources-bytes)).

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
| `data_type` | string | required | a Zarr v3 data type, which [§3](#3-levels) gives |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | `0` |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` |

This document names its arrays' type, [`NdpiArray`](#type-ndpiarray), after this one, by the
members it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape, `codecs`, `dimension_names`
and `attributes`); the members it does not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that order: `t` (time), `c`
(channel), `z`, `y`, `x` (space). `y` and `x` are always present; [§3](#3-levels) says when the
others are (in this convention, `c` always and `z` with focal planes).

**Codecs.** `codecs` is built from these, in the order of their step: at most one codec of each
step, and always one of step 3.

| step | codec | when |
|---|---|---|
| 1 | `{"name": "transpose", "configuration": {"order": [...]}}` | a chunk's bytes hold the channel axis last ("interleaved"). `order` lists the array's axis indices in stored order: every axis except `c` in array order, then `c` |
| 3 | `{"name": "imagecodecs_jpeg"}` | JPEG: one complete JPEG stream per chunk, ISO/IEC 10918-1 with the JFIF/Adobe color conventions, decoding to the chunk's `[y, x, c]`, after which `transpose` applies |
| 3 | `{"name": "imagecodecs_jpegxr"}` | JPEG XR: one stream per chunk (ITU-T T.832 with its container), decoding to the chunk's `[y, x]`, or, when interleaved, to `[y, x, c]` with the samples in R, G, B order, after which `transpose` applies, as the [CZI convention §3.1](../czi/spec.md#31-pixel-types-and-codecs) defines it |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own or imagecodecs-zarr's. This table lists them, one row per codec, by name:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `imagecodecs_jpeg` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpegxr` | imagecodecs-zarr | imagecodecs-zarr |  |
| `transpose` | zarr-python | zarr-python |  |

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
    "axes": [{"name": "c", "type": "channel"}, ...],
    "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [...]}]}, ...]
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
| `attributes` | object | required | `ome`, an [`OmeImage`](#type-omeimage), and the members of a [`Declaration`](#type-declaration): the image is the root, which declares the convention |

<a id="type-omeimage"></a>**`OmeImage`**, `M`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`Multiscale`](#type-multiscale) | required | one multiscale |
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`; in this convention always present ([§4](#4-the-image), **omero**) |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | optional | present only when the convention gives one: this convention gives none ([§4](#4-the-image)) |
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's arrays, in their order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | the pyramid levels, full resolution first |

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"c"`, `"z"`, `"y"` or `"x"` (**Axes**, [§9](#9-arrays)) |
| `type` | string | required | `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | an OME-NGFF unit ([§11](#11-units)), only when [§4](#4-the-image) gives one (**Scale**) |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"`, `"1"`, ... in order |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), followed by a [`Translation`](#type-translation) only where [§4](#4-the-image) gives one (**Position**) |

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
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per sample, as [§4](#4-the-image) gives them (**omero**) |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present when the convention gives the channel a window: in this convention, always, its data type's whole range ([§4](#4-the-image)) |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

## 11. Units

The axes' units are OME-NGFF units: `x` and `y` have the unit `micrometer` when
[§4](#4-the-image) gives them one (**Scale**), `z` has `micrometer` when its offsets are evenly
spaced, and `c` has none.

**Translations.** Where the convention places the image in space ([§4](#4-the-image),
**Position**), the translation applies to every level, and is 0 for every axis it does not name. A
position given for the center of an image of level-0 size `W0 × H0` with x and y scales `sx`, `sy`
becomes the translation `x = cx − W0 × sx / 2`, `y = cy − H0 × sy / 2` (products first).

## 12. Source metadata as JSON

[§5](#5-source-metadata) lists the source's fields and how each becomes a member of `S`. Unless it
says otherwise:

- **Names.** A field's member is named as the format's own specification names the field, and
  members appear in the order the section lists them. A field the source does not have is absent
  (not `null`). The order of an object's members is not significant: producers compare JSON values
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
exactly. An integer of the source's binary fields is within its field's width.

These rules apply to values the convention translates from the source's bytes; it copies no JSON
document of the source. Where the convention uses a number in the layout, it uses the binary64
value.

## 13. The source's bytes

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
