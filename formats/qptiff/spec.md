# QPTIFF

The Zarr layout of an Akoya Biosciences (formerly PerkinElmer) QPTIFF file:
the whole-slide scans of the Vectra and Vectra Polaris scanners (`.qptiff`),
and the unmixed component data inForm writes (`.tif`). QPTIFF is a TIFF
whose images each carry a `PerkinElmer-QPI-ImageDescription` XML; this
convention builds on the [TIFF convention](../tiff/spec.md). The rules every refkv convention may follow
that this one follows are stated for it in [Part 3](#part-3-the-conventions-general-rules).
How refkv produces this layout as a reference store is the QPTIFF profile,
[Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `329ea136-2f55-4c27-b6f4-8e60ca2109b8` ·
Schema: [schema.json](schema.json)

Changes: [changes/qptiff/](changes/), one file per change.

Added 2026-10-21.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

The format is described by Akoya's "PerkinElmer image format" note
(`PKI_Image Format.docx`, 2015, with its public sample files at
<https://downloads.openmicroscopy.org/images/Vectra-QPTIFF/>), which this
convention follows where the samples do.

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
| `zarr.json` | group | [`ImageGroup`](#type-imagegroup) | the root: the image ([§4.3](#43-arrays)) |
| `zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | `M`: one multiscale, with the name, axes, scales and translation of [§4.3](#43-arrays), one level per array; `omero` with one [`QptiffOmeroChannel`](#type-qptiffomerochannel) per channel ([§4.3](#43-arrays)) |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"qptiff"`, `version` the convention's version, `source.url` the file's URL, `source.size` its size |
| `zarr.json#/attributes/refkv_zarrified/qptiff` | attribute | [`TiffRoot`](../tiff/spec.md#type-tiffroot) | the root's source metadata ([§5](#5-source-metadata)) |
| `<L>/zarr.json` | array | [`QptiffArray`](#type-qptiffarray) | level `L` ([§3](#3-images-and-channels), [§4.3](#43-arrays)) |
| `<L>/c/<coords>` | chunk | [`QptiffChunk`](#type-qptiffchunk) | a tile or strip of an image of level `L`, present when its byte count is more than 0 ([§4.3](#43-arrays), **Chunks**; [§7](#7-qptiff-profile)) |
| `refkv_source/file` | object | [the reference `(0, 0, Z)`](#table-source) | the file's bytes, whole, `Z` its size; present when `Z` is not 0 ([§12](#12-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<L>` | the level's index, from 0, in decimal |
| `<coords>` | the chunk's coordinates, in decimal, one key segment each: `<c>/<row>/<column>`, `c` only when the axis is present, then the tile row and column, or the strip index and 0 (so it stands for two or three segments) |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with the source
metadata of [§5](#5-source-metadata) as the member `"qptiff"`; `refkv_source` has no source metadata. Its CMO is:

```json
{
  "uuid": "329ea136-2f55-4c27-b6f4-8e60ca2109b8",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/qptiff/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/qptiff/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a QPTIFF source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO, with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"329ea136-2f55-4c27-b6f4-8e60ca2109b8"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/qptiff/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-qptiff-v<N>/formats/qptiff/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/qptiff/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-qptiff-v<N>/formats/qptiff/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a QPTIFF source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, and what the URLs of each name, are those of
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**.

## 2. The source

The file is a TIFF (magic 42) or BigTIFF (magic 43), in either byte order,
whose first IFD's Software tag (305) is ASCII text starting with
`PerkinElmer-QPI` ([§7](#7-qptiff-profile) says how
that is tested). Its **IFDs** are the image file directories of its **main
chain**, which starts at the header's first-IFD offset and ends at a
next-IFD offset of 0, and MUST have at least one IFD; **IFD 0** is its
first. The SubIFDs of an IFD (tag 330) are read as the
[TIFF convention §2](../tiff/spec.md#2-the-source) says, for the source metadata
only: the layout uses the main chain alone. Of duplicate tags in an IFD,
the first is used.

The layout uses the tags of the [TIFF convention's table](../tiff/spec.md#2-the-source)
(with their defaults, the strip tags included; field types and counts as the profile checks
them), and these:

| tag | name | kind | default |
|---|---|---|---|
| 286, 287 | XPosition, YPosition | scalar (RATIONAL) | none |

An IFD's **format** is the tuple of [the TIFF convention §2](../tiff/spec.md#2-the-source)
(BitsPerSample, SamplesPerPixel, SampleFormat, PlanarConfiguration,
Compression, Predictor, and PhotometricInterpretation when Compression is
7), computed as it says, for IFD 0 and for every IFD that becomes part of a
level ([§3](#3-images-and-channels)); a failure rejects the input.

**The QPI description.** An IFD's **QPI description** is read from its
ImageDescription (270) when that has field type ASCII (2): let `D` be its
bytes up to the first NUL; if `D` is valid UTF-8, its text `X` is read with
the tag scan of [the TIFF convention §3](../tiff/spec.md#3-ome-xml) (skipped
sections, tags, attribute values and the decoding of references as there),
tracking depth: a start tag that is not self-closing opens an element, and
an end tag closes one. The description is the first start tag named
`PerkinElmer-QPI-ImageDescription` found at depth 0 (outside every
element); without one, or when `D` is not UTF-8 or the tag is not ASCII,
the IFD has **no QPI description**. Within it, the layout reads the
**direct children** (the start tags at depth 1, inside the root element and
no other) named `ImageType`, `Name`, `Color` and `SlideID`: of each name,
the first that is not self-closing. A child's **text** is the characters of
`X` from the end of its start tag to the start of the next tag, with skipped
sections removed, references decoded as attribute values are, and leading
and trailing whitespace removed. Elements nested deeper (the `Name` inside
a `ScanProfile`, a `Responsivity` filter's) are not read. The description's
XML declaration says `encoding="utf-16"`, but the bytes are ASCII; the
declaration is a skipped section.

An IFD's **kind** is its `ImageType` text: `FullResolution`,
`ReducedResolution`, `Thumbnail`, `Overview`, `Label`, another string, or
none (no QPI description, or no `ImageType` child). Only the first two
shape the layout; the others, and any IFD whose kind is none or unknown,
are kept in the source metadata and otherwise ignored.

## 3. Images and channels

- **Channels.** IFD 0 MUST have a QPI description, and its kind MUST be
  `FullResolution`. The **channels** are the main-chain IFDs from IFD 0 to
  the last of the FullResolution IFDs that start the chain; their count `N`
  is at least 1. Channel `c` (from 0) is the IFD at index `c`. A
  FullResolution IFD later in the chain, after an IFD of another kind,
  rejects the input. When `N > 1`, IFD 0's SamplesPerPixel MUST be 1
  (several RGB channels are not supported).
- **Levels.** Level 0 is the channels. The ReducedResolution IFDs of the
  chain, in chain order, are taken `N` at a time: each run of `N` is the
  next level, its `c`-th IFD the level's image of channel `c`. Their count
  MUST be a multiple of `N`. IFDs of other kinds between them (the Thumbnail
  between level 0 and level 1) are skipped. The levels are numbered 0, 1,
  ... in that order.
- **Within a level**, every IFD MUST have ImageWidth and ImageLength, both
  at least 1, and all the IFDs MUST have the same width, length, format and
  tiling ([§4.2](#42-tiles-and-strips): tiled with the same TileWidth and
  TileLength, or in strips with the same RowsPerStrip). Every IFD of every
  level MUST have IFD 0's format. A level after the first MUST be strictly
  smaller than the level before in both width and length.
- A channel's **name** is the `Name` text of its FullResolution IFD, and
  its **color** the `Color` text; the image's **name** is IFD 0's `SlideID`
  text. The ReducedResolution IFDs' names are not used (the scanners'
  brightfield levels have none).

## 4. The image

### 4.1 Data types and codecs

The data type and codecs are those of [the TIFF convention §4.3](../tiff/spec.md#43-data-types-and-codecs),
including its requirements on JPEG, FillOrder and YCbCr subsampling, its LZW row
(`bytes`, `refkv.tiff_lzw`: the scanners' default), its Predictor 2 (`imagecodecs_delta`
before `bytes`), its Predictor 3 (`imagecodecs_floatpred` in place of `bytes`) and its rejection of
other predictors.

### 4.2 Tiles and strips

An IFD is tiled or in strips as [the TIFF convention §2](../tiff/spec.md#2-the-source) says (an IFD
with TileWidth and TileLength is tiled, and MUST have both of its tile tables, TileOffsets and
TileByteCounts or, in an IFD with neither, StripOffsets and StripByteCounts, with TileWidth and
TileLength at least 1), and
a level in strips has the rows per strip `R`, the chunks of `R` rows and the padding of a
short last strip of [the TIFF convention §4.5](../tiff/spec.md#45-strips) (its limits on the
padding and on the bytes an LZW tail reads included, which refuse the input whatever the
level; here they are the budgets `qptiff.max_padding` and `qptiff.max_tail_read` of
[spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits), and an LZW tail is read within the
same fixed bounds whatever they are), with one difference: a level whose short last strip cannot be padded (a
compression other than uncompressed and LZW) is not a level, and its images stay in the
source metadata. If level 0 would be left out, the input is rejected. (The scanners write 512 × 512 tiles for images larger than
about 2K × 2K, and strips of 16 rows for smaller ones, so the smallest levels of a pyramid,
and inForm's component data, are in strips.)

### 4.3 Arrays

The hierarchy is one image at the root ([§10](#10-images)),
with one array per level at path `"<level>"`. Let `spp` be IFD 0's
SamplesPerPixel. The channel count is `N` when `spp` is 1, else `spp` (one RGB channel,
whose samples are the channel axis). The axes, in this order, and along each, a level's
shape and chunk shape and the image's scale (level `L` has width `WL` and length `HL`,
level 0 width `W0` and length `H0`):

| axis | present when | shape | chunk shape | scale of level `L` | unit |
|---|---|---|---|---|---|
| `c` | `N > 1` or `spp > 1` | the channel count | `spp` if interleaved (`spp > 1` and PlanarConfiguration 1), else 1 | 1 | none |
| `y` | always | the level's ImageLength `HL` | for a tiled level, its TileLength; for a level in strips, `R` | `PY × (H0 / HL)` | `y`'s (**Pixel size**) |
| `x` | always | the level's ImageWidth `WL` | for a tiled level, its TileWidth; for a level in strips, the level's ImageWidth | `PX × (W0 / WL)` | `x`'s (**Pixel size**) |

The chunk grid is always the regular grid of that chunk shape: a short last strip is
padded ([§4.2](#42-tiles-and-strips)). (In a scale, the division is computed first.)

<a id="type-qptiffarray"></a>**`QptiffArray`**, level `L`'s `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | each present axis's shape, above |
| `data_type` | string | required | from [§4.1](#41-data-types-and-codecs) |
| `chunk_grid` | object | required | regular, its chunk shape each present axis's chunk shape, above |
| `codecs` | array of object | required | from [§4.1](#41-data-types-and-codecs) |
| `dimension_names` | array of string | required | the axes present, above |
| `attributes` | object | required | `{}` |

- **Pixel size.** `PX`, `PY` and the units of `x`, `y` are those of the
  [TIFF convention §4.4](../tiff/spec.md#44-arrays)'s resolution-tag rule (its third
  rule, from IFD 0's XResolution, YResolution and ResolutionUnit, 2 or 3,
  when the pixel is under 25.4 µm): the scanners write ResolutionUnit 3 and
  the pixels per centimeter, and 96 dots per inch when the resolution is
  unknown. Otherwise `PX`, `PY` are 1 with no unit. `c` has no unit.
- **Position.** The image has a translation ([§11](#11-units)),
  the same at every level, when `x` and `y` have units and IFD 0 has
  XPosition `n / d` and YPosition `n' / d'` with `d` and `d'` not 0: the
  translation is `x = (n / d) × u`, `y = (n' / d') × u`, where `u` is
  25400 for ResolutionUnit 2 and 10000 for 3 (the positions are in
  ResolutionUnits, and name the image's upper-left corner), and 0 for `c`.
  The translation MUST be finite.
- **Name:** IFD 0's `SlideID` text, if present and not empty.
- **Chunks:** for channel `c` of a level, its IFD's tiles (or strips) are
  numbered `k = s × T + j`, where `T` is the number of tiles (strips) per
  sample plane (`ceil(H / TileLength) × ceil(W / TileWidth)`, or the strip
  count), `j` runs row-major over the tile grid (down the strips), and `s`
  is the sample when `spp > 1` and planar (else 0). Both offset and byte
  count tables MUST have `T` times the number of sample planes values. The
  chunk with coords `c` (the channel, or the sample `s`, or 0 when
  interleaved; only when `c` is present), then the tile row and column (the
  strip index and 0), is tile `k`. It is present when its byte count is
  more than 0, and absent (the fill value) otherwise. Its bytes are the
  tile's or strip's, encoded as the codecs say (a short last strip's, with
  its padding, [§4.2](#42-tiles-and-strips)); for JPEG, as
  [the TIFF convention §4.4](../tiff/spec.md#44-arrays) says of a tile: a complete
  stream with the IFD's JPEGTables and an explicit color transform, with
  the same requirements on JPEGTables and on the tile's length. Its
  reference is a [`QptiffChunk`](#type-qptiffchunk) ([§7](#7-qptiff-profile)).

**omero.** `M` has `"omero"`, an [`Omero`](#type-omero), next to
`multiscales`, with one [`QptiffOmeroChannel`](#type-qptiffomerochannel) per channel of the
`c` axis (one when there is no `c` axis). Channel `c`'s name qualifies when it is present,
not empty and at most 256 bytes.

<a id="type-qptiffomerochannel"></a>**`QptiffOmeroChannel`**, an
[`OmeroChannel`](#type-omerochannel):

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | with `spp = 1`, channel `c`'s name when it qualifies, else `C<c>`; with `spp > 1`, channel 0's name (when it qualifies) followed by a space and the sample's letter (below), or that letter alone |
| `color` | string | required | with `spp = 1`, its `Color` text when that is three decimal integers from 0 to 255 separated by commas (whitespace around each allowed), as six uppercase hex digits `RRGGBB`, else `FFFFFF`; with `spp > 1`, the sample's color (below) |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | the channel's **window** (below); absent for a `float32` channel without a sampled window |

With `spp > 1`, the samples' letters and colors:

| `spp` | channels | letter of sample `s` | color |
|---|---|---|---|
| 3 | three | `R`, `G` or `B` | `FF0000`, `00FF00`, `0000FF` |
| any other | `spp` | `S<s>` | `FFFFFF` |

Every channel has `"active": true` and, but for a `float32` channel
without a sampled window, a **window**, as in [the TIFF convention
§4.4](../tiff/spec.md#44-arrays): a QPTIFF records no display range
(SMinSampleValue and SMaxSampleValue, when present, are the data's
extremes, not a display setting), so the window is sampled from the
middle chunk of each channel of the last level, there in steps 1 to 3,
when `spp` is not 3 (an RGB image, whose samples keep the type's range)
and Compression is 1, 5 (LZW, decoded as [§4.1](#41-data-types-and-codecs)
says, into the chunk's size) or 8 or 32946 (Deflate), with Predictor 2's differences summed
back and Predictor 3 undone; a level in strips
has the chunk shape above, and a padded last strip's rows past the image
are not values. A channel without a sampled window has, with an integer
data type, the window of the type's whole range (0 to 255 for `uint8`),
and with `float32` none, which has no such range.

The members are written in the order label, color, active, window, and
the window's in the order min, max, start, end.

## 5. Source metadata

The root's source metadata `S` is a [`TiffRoot`](../tiff/spec.md#type-tiffroot)
(`{"byte_order": "little" | "big", "bigtiff": true | false}`), as the TIFF convention's. Everything
else the file holds is in its bytes, which the hierarchy references at `refkv_source/file`
([§12](#12-the-sources-bytes)): every QPI description, the ScanProfile
included, is in its IFD's ImageDescription; the channel names and colors the layout reads are also
in `omero`.

## 6. Example

A fluorescence scan at `https://example.org/slide.qptiff`, the 65,154-byte
`qptiff_fl_uint8_lzw.qptiff` of refkv's test fixtures: three `uint8`
channels (DAPI, Cy3 & TRITC, Opal 520) of 96 × 128 pixels in 32 × 32 LZW
tiles, a thumbnail, two reduced levels (48 × 64 in tiles; 24 × 32 in two
strips of 16 and 8 rows), an overview and a label. The root's property and
OME metadata:

```json
{
  "profile": "qptiff",
  "version": 0,
  "source": {"url": "https://example.org/slide.qptiff", "size": 65154},
  "qptiff": {"byte_order": "little", "bigtiff": false}
}
```

```json
{
  "version": "0.5",
  "multiscales": [{
    "name": "Fixture-Slide",
    "axes": [{"name": "c", "type": "channel"}, {"name": "y", "type": "space", "unit": "micrometer"},
             {"name": "x", "type": "space", "unit": "micrometer"}],
    "datasets": [
      {"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [1, 0.49800796812749004, 0.49800796812749004]},
                                                  {"type": "translation", "translation": [0, 484400.0, 88600.0]}]},
      {"path": "1", "coordinateTransformations": [{"type": "scale", "scale": [1, 0.9960159362549801, 0.9960159362549801]},
                                                  {"type": "translation", "translation": [0, 484400.0, 88600.0]}]},
      {"path": "2", "coordinateTransformations": [{"type": "scale", "scale": [1, 1.9920318725099602, 1.9920318725099602]},
                                                  {"type": "translation", "translation": [0, 484400.0, 88600.0]}]}
    ]
  }],
  "omero": {"channels": [
    {"label": "DAPI", "color": "0000FF", "active": true, "window": {"min": 0, "max": 255, "start": 13, "end": 251}},
    {"label": "Cy3 & TRITC", "color": "FF3C9D", "active": true, "window": {"min": 0, "max": 255, "start": 16, "end": 252}},
    {"label": "Opal 520", "color": "00FF00", "active": true, "window": {"min": 0, "max": 255, "start": 15, "end": 253}}
  ]}
}
```

Level `0` is `uint8` of shape `[3, 96, 128]` with chunk shape `[1, 32, 32]`
and codecs `[{"name": "bytes"}, {"name": "refkv.tiff_lzw"}]`; its chunk
`0/c/1/2/3` is tile 11 of IFD 1 (channel 1, tile row 2, column 3). Level
`2`, in strips, has shape `[3, 24, 32]` and chunk shape `[1, 16, 32]`; its
chunk `2/c/0/1/0` is the second strip of the level's DAPI image, 8 rows
high, padded to 16 by a tail spliced into its LZW stream. The thumbnail, overview and label, which
the layout leaves out, and each IFD's ImageDescription (IFD 0's holds the ScanProfile) are in the
file's bytes, `refkv_source/file`.

# Part 2. The profile

The QPTIFF profile of [spec/zarrify.md](../../spec/zarrify.md) is [§7](#7-qptiff-profile) of this document. It builds on the TIFF profile
([tiff.md §7](../tiff/spec.md#7-tiff-profile), [tiff.md](../tiff/spec.md#part-2-the-profile)). What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 7. QPTIFF profile

**Detector** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/qptiff/profile.json](../../formats/qptiff/profile.json), after NDPI's detector and before the TIFF profile's
signature): the detection test below, which reads the first IFD's entries and its Software value. A
file named as `qptiff` ([spec/zarrify.md §1.7](../../spec/zarrify.md#17-named-inputs-and-layouts)) is rejected by
the header checks of [tiff.md §7.1](../tiff/spec.md#71-reading), or, when the test does not match it, with `not a
QPTIFF file: its first IFD's Software tag does not start with PerkinElmer-QPI`.

Akoya QPTIFF files are TIFFs or BigTIFFs, in either byte order, whose
images each carry a QPI description. They are read by [tiff.md §7.1](../tiff/spec.md#71-reading)
([tiff.md](../tiff/spec.md#71-reading)) with the changes below, with the tags of
[the convention §2](#2-the-source) (the TIFF table and the two it adds) as
the checked tags.

**Detection.** Let `O` be the first-IFD offset of a TIFF header (bytes 0–1 `II` or `MM`, giving
the byte order; magic 42; `O` the `u32` at bytes 4–7) or a BigTIFF header (magic 43, offset size 8,
reserved word 0; `O` the `u64` at bytes 8–15). A file with neither header is not a QPTIFF. The
file is a QPTIFF if the entry count at `O` and the
entries it counts lie within the file, an entry among them has tag 305
(Software; of several, the first), with field type ASCII (2) and a count of
at least 15, its value lies within the file, and the value's first 15 bytes
are `PerkinElmer-QPI`. Otherwise the detector does not match, and another profile may (the TIFF
profile's signature, [tiff.md §7](../tiff/spec.md#7-tiff-profile)). The test itself never rejects;
the IFD at `O` of a QPTIFF is read as the first IFD of the main chain, with every check of
[tiff.md §7.1](../tiff/spec.md#71-reading).

**Reading.** The IFDs, limits and checks of [tiff.md §7.1](../tiff/spec.md#71-reading)
apply (the main chain, its SubIFDs to depth 4, the budget `qptiff.max_depth`, at most 100000 IFDs,
the budget `qptiff.max_ifds`, and the IFDs pointer tags lead to within the budgets `qptiff.max_depth`
and `qptiff.max_tries`, of [spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits); the
field type, count and place of every tag of the table in every IFD read,
XPosition and YPosition being RATIONAL tags). These values are read
([tiff.md §7.1](../tiff/spec.md#71-reading), **Values read**):

| of | values read |
|---|---|
| every main-chain IFD | every tag of the table but the tile and strip tables (TileOffsets, TileByteCounts, StripOffsets, StripByteCounts), and its ImageDescription when its field type is ASCII (2), for the QPI description ([the convention §2](#2-the-source)) |
| every IFD of every level | its tile tables, or its strip tables |
| every IFD of a level in LZW strips whose last strip is short | the bytes of its last strip (of each sample plane), for the tail of [the convention §4.2](#42-tiles-and-strips) |
| after them, each sampled chunk of the `omero` windows ([the convention §4.3](#43-arrays)) | its bytes, the source ranges its reference names. These reads and their decoding never reject the input: a chunk that does not decode is not sampled |

Each value read of an integer type MUST be at most 2^53 − 1. Nothing else
is read for the layout.

**Rejection.** The input is rejected when a check fails, and when the
convention gives it no layout: wherever the convention says that the input
is rejected, or that something MUST hold and it does not
([the convention §2–§4](#2-the-source)). The input is rejected with the
reason the profile meets first, in this order: the baseline ([the
convention §3](#3-images-and-channels): IFD 0's description and kind, a
late FullResolution image, the samples per pixel of several channels), IFD
0's predictor, the count of ReducedResolution images, then level by level
(each IFD's size, format, samples and tiling, the level's uniformity and
size), then the data type and codecs, then each level's tiles or strips
(their tables' counts, each tile within the file), then the padding of each
level in strips (a last strip that does not decode to its size; level 0 of
a compression that cannot be padded), then the translation.

**Chunks.** Every chunk that the convention says is present ([the
convention §4.3](#43-arrays)) is the entry `<level>/c/<coords>`, whose reference is a
[`QptiffChunk`](#type-qptiffchunk):

<a id="type-qptiffchunk"></a>**`QptiffChunk`**, the reference of tile (or strip) `k`, with
byte count `n > 0`, `offset` TileOffsets (StripOffsets) and `n`
TileByteCounts`[k]` (StripByteCounts`[k]`), a tiled IFD's TileOffsets and TileByteCounts being
its tile tables ([the convention §4.2](#42-tiles-and-strips)):

| part | range | presence | value |
|---|---|---|---|
| the tile or strip | source range `(0, offset[k], n)` | optional | but for JPEG and an LZW short last strip: the tile's or strip's bytes |
| the zero rows | `Z`, source range `(i, 0, z)` | optional | for an uncompressed short last strip that lacks `z > 0` bytes of the chunk's size ([the convention §4.2](#42-tiles-and-strips)), after the strip: the first `z` bytes of the output's zero data source `i` ([§1.2](../../spec/zarrify.md#12-input)), as in a [`TiffChunk`](../tiff/spec.md#type-tiffchunk) |
| the strip before the cut | source range `(0, offset[k], p)` | optional | for an LZW short last strip: `p` the bytes before the cut's byte |
| the tail | `T`, a literal range | optional | for an LZW short last strip: the literal tail |
| a JPEG tile or strip | the ranges of a [`TiffChunk`](../tiff/spec.md#type-tiffchunk) | optional | for JPEG, in place of the others: the ranges of [tiff.md §7.3](../tiff/spec.md#73-chunks) (its first 2 bytes, the shared prefix `P` of its IFD, the rest), with the same requirements |

A short last strip thus has, when uncompressed, the ranges `[(0, offset[k], n), Z]`, and
when LZW, the ranges `[(0, offset[k], p), T]`; any other tile or strip but a JPEG one has the
single range `(0, offset[k], n)`. The sources are numbered by
[§1.2](../../spec/zarrify.md#12-input)'s order of first use, over the references in the order of their
keys. Besides
the references and the root's and the arrays' `zarr.json`, the archive's entry is the reference to
the file's bytes, `refkv_source/file` ([§12](#12-the-sources-bytes)).

### 7.1 The description

This section is not part of the convention. The parser returns, beside the IR, a description of the
file as formats/tiff/spec.md [§7.6](../tiff/spec.md#76-the-description) specifies a TIFF's, with the tags of
[§2](#2-the-source)'s table (the position tags with them), and none of the structures of a first
IFD's ImageDescription. Each IFD's `qpi` holds its ImageDescription's QPI elements as
[§3](#3-images-and-channels) reads them: `image_type`, `name`, `color` and `slide_id`, the root's
direct children `ImageType`, `Name`, `Color` and `SlideID` (the first of each, references decoded and
white space trimmed, null where absent); `qpi` is null where the ImageDescription is not a QPI
description. The channels, levels, scales and position are the projection's.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 8. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's QPTIFF profile writes. In an output a plugin wrote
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
{"profile": "qptiff", "version": N, "source": {"url": "<U>", "size": Z}, "qptiff": S}
```

`N` is the convention's version, and `S` is the root's **source metadata**, an object whose
content [§5](#5-source-metadata) specifies.

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"qptiff"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"qptiff"` | object | optional | `S`, the root's source metadata, a [`TiffRoot`](../tiff/spec.md#type-tiffroot); present only when `S` has at least one member |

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
| `data_type` | string | required | a Zarr v3 data type, which [§4.1](#41-data-types-and-codecs) gives |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | `0` |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` |

This document names its arrays' type, [`QptiffArray`](#type-qptiffarray), after this one, by the
members it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape, `codecs`, `dimension_names`
and `attributes`); the members it does not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that order: `t` (time), `c`
(channel), `z`, `y`, `x` (space). `y` and `x` are always present; [§4.3](#43-arrays) says when the
others are (in this convention, `c` only).

**Codecs.** `codecs` is built from these, in the order of their step: at most one codec of each
step, and always one of step 3.

| step | codec | when |
|---|---|---|
| 1 | `{"name": "transpose", "configuration": {"order": [...]}}` | a chunk's bytes hold the channel axis last ("interleaved"). `order` lists the array's axis indices in stored order: every axis except `c` in array order, then `c` |
| 2 | `{"name": "imagecodecs_delta", "configuration": {"axis": a, "dist": 1}}` | the chunk's bytes hold an integer data type's values as differences along `x` (**Delta**, below). `a` is the index of `x` in stored order: the last axis, or the one before last when `codecs` has `transpose` |
| 3 | `{"name": "bytes"}` (no `configuration`) | a 1-byte data type |
| 3 | `{"name": "bytes", "configuration": {"endian": "little"}}`, or `"big"` | a larger data type |
| 3 | `{"name": "imagecodecs_floatpred", "configuration": {"axis": a, "dist": 1}}` | the chunk's bytes hold a float data type's values through TIFF's floating-point predictor (**Floatpred**, below). `a` is as for `imagecodecs_delta` |
| 3 | `{"name": "imagecodecs_jpeg2k"}` | JPEG 2000: one codestream per chunk, decoding to the chunk's `[y, x]`, or, when interleaved, to `[y, x, c]`, after which `transpose` applies |
| 3 | `{"name": "imagecodecs_jpeg"}` | JPEG: one complete JPEG stream per chunk, ISO/IEC 10918-1 with the JFIF/Adobe color conventions, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 |
| 3 | `{"name": "imagecodecs_lerc"}` | LERC: one stream per chunk, in Deflate or zstd or not, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 |
| 3 | `{"name": "imagecodecs_webp", "configuration": {"hasalpha": h}}` | WebP: one stream per chunk, decoding to the chunk's `[y, x, c]` of 4 samples when `h` and 3 otherwise |
| 3 | `{"name": "imagecodecs_jpegxl"}` | JPEG XL: one stream per chunk, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 |
| 3 | `{"name": "imagecodecs_packints", "configuration": {"bitspersample": b, "runlen": n}}` | samples of `b` bits, most significant first, in rows of `n` samples each starting on a whole byte, into the data type |
| 3 | `{"name": "imagecodecs_ccittfax4"}` | CCITT Group 4 (ITU-T T.6): one stream per chunk, decoding to the chunk's `[y, x]`, a coded black run 1 and a white one 0 |
| 3 | `{"name": "imagecodecs_eer", "configuration": {"shape": [h, w], "skipbits": s, "horzbits": a, "vertbits": b}}` | Electron Event Representation: one frame per chunk, of that shape, decoding to one bit a pixel |
| 4 | `{"name": "imagecodecs_packbits"}` | the bytes are TIFF PackBits streams ([tiff.md §4.3](../tiff/spec.md#43-data-types-and-codecs)), run-length coded, unlike the zarr-extensions' `packbits` |
| 4 | `{"name": "numcodecs.zlib", "configuration": {"level": 1}}` | the bytes are zlib streams (RFC 1950) |
| 4 | `{"name": "refkv.tiff_lzw"}` | the bytes are TIFF LZW streams (TIFF 6.0 §13: codes packed most significant bit first, with the "early change"), each read until its output reaches the chunk's bytes ([§4.1](#41-data-types-and-codecs), [tiff.md §4.3](../tiff/spec.md#43-data-types-and-codecs)) |
| 4 | `{"name": "zstd", "configuration": {"level": 0, "checksum": false}}` | the bytes are Zstandard frames |
| 4 | `{"name": "imagecodecs_lzma"}` | the bytes are xz streams |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own (and its names for numcodecs' codecs), imagecodecs-zarr's, or refkv's own,
which are named `refkv.<codec>`. This table lists them, one row per codec, by name:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `imagecodecs_ccittfax4` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_delta` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_eer` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_floatpred` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpeg` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpeg2k` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpegxl` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_lerc` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_lzma` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_packbits` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_packints` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_webp` | imagecodecs-zarr | imagecodecs-zarr |  |
| `numcodecs.zlib` | zarr-python | zarr-python |  |
| `refkv.tiff_lzw` | refkv | refkv | [§4.1](#41-data-types-and-codecs), [tiff.md §4.3](../tiff/spec.md#43-data-types-and-codecs) |
| `transpose` | zarr-python | zarr-python |  |
| `zstd` | zarr-python | zarr-python |  |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says: QPTIFF's LZW streams can run past their tile, which `imagecodecs_lzw` does not allow. refkv's
Python package provides its own codecs to zarr-python through the `zarr.codecs` entry points, and
the `images` extra installs imagecodecs-zarr.

**Delta.** `imagecodecs_delta` is an array-to-array codec, so in decoding it applies to the array
`bytes` gives, in stored order, before `transpose` reorders it. It replaces each value by the sum
of it and every value before it along axis `axis`, the other indices fixed (with `dist` 1, a
cumulative sum), in the data type's integer arithmetic: modulo 2^bits, as two's complement for
`int`. It undoes TIFF's horizontal differencing (Predictor 2,
[tiff.md §4.3](../tiff/spec.md#43-data-types-and-codecs)), which starts again at each row of a tile or
strip, and differences each of a pixel's interleaved samples with the same sample of the pixel
before: the samples are an axis of their own, so a sum along `x` runs over each apart. It decodes
as `imagecodecs.delta_decode(chunk, axis=axis, dist=1)` does. (zarr-python's `numcodecs.delta`,
numcodecs' `Delta`, differences the chunk flattened, across its rows and samples, so it does not
undo a horizontal predictor.)

**Floatpred.** `imagecodecs_floatpred` is an array-to-bytes codec, in the place of `bytes`, so in
decoding it gives the array `transpose` then reorders. It undoes TIFF's floating-point predictor
(Predictor 3, [tiff.md §4.3](../tiff/spec.md#43-data-types-and-codecs)). Each row along axis `axis` holds
the most significant bytes of its values, then their next bytes and so on, whatever the byte
order, each byte stored less the byte one sample before it, modulo 256. A chunk with an axis after
`axis` has that axis's length of samples a pixel, and the step is that length. It decodes as
`imagecodecs.floatpred_decode(chunk, axis=axis, dist=1)` does, to values in the platform's byte
order (a `dist` of the sample count is not what interleaved samples need, and imagecodecs refuses
one of 3).

JPEG 2000 decoding follows OpenJPEG, as imagecodecs does: a 3-component codestream whose first
component is at full resolution and whose other two are subsampled holds YCbCr, and decodes to RGB
(as in Aperio's compression 33003).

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
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`; in this convention always present ([§4.3](#43-arrays), **omero**) |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | optional | present only when [§4.3](#43-arrays) gives one (**Name**) |
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's arrays, in their order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | the pyramid levels, full resolution first |

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"c"`, `"y"` or `"x"` (**Axes**, [§9](#9-arrays)) |
| `type` | string | required | `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | an OME-NGFF unit ([§11](#11-units)), only when [§4.3](#43-arrays) gives one (**Pixel size**) |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"`, `"1"`, ... in order |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), followed by a [`Translation`](#type-translation) only where [§4.3](#43-arrays) gives one (**Position**) |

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
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per channel, each a [`QptiffOmeroChannel`](#type-qptiffomerochannel) ([§4.3](#43-arrays)) |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present when the convention gives the channel a window: in this convention, but for a `float32` channel without a sampled window ([§4.3](#43-arrays)) |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

## 11. Units

The axes' units are OME-NGFF units: `x` and `y` have the unit `micrometer` when
[§4.3](#43-arrays) gives them one (**Pixel size**), and `c` has none.

**Translations.** Where the convention places the image in space ([§4.3](#43-arrays),
**Position**), the translation applies to every level, and is 0 for every axis it does not name.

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
