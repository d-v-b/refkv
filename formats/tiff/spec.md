# TIFF

The Zarr layout of a TIFF or BigTIFF file, including OME-TIFF and JPEG-tiled
slides such as Aperio SVS, and the translation of its tags into JSON. The rules every refkv
convention may follow that this one follows are stated for it in
[Part 3](#part-3-the-conventions-general-rules). How refkv produces this layout as a reference
store is the TIFF profile, [Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `48e9ac4e-1156-4a62-955e-20467d9c2700` ·
Schema: [schema.json](schema.json)

Changes: [changes/tiff/](changes/), one file per change.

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
| `zarr.json` | group | [`ImageGroup`](#type-imagegroup) | the root: the image ([§4.4](#44-arrays)) |
| `zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | `M`: one multiscale, with the name, axes, scales and translation of [§4.4](#44-arrays), one level per array; `omero` as [§4.4](#44-arrays) says, its channels [`TiffOmeroChannel`](#type-tiffomerochannel)s |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"tiff"`, `version` the convention's version, `source.url` the file's URL (the named file's, for an input read as a store, [§7.4](#74-several-files)), `source.size` a file input's size |
| `zarr.json#/attributes/refkv_zarrified/tiff` | attribute | [`TiffRoot`](#type-tiffroot) | the root's source metadata ([§5](#5-source-metadata)) |
| `<L>/zarr.json` | array | [`TiffArray`](#type-tiffarray) | level `L` ([§4.2](#42-pyramid-levels), [§4.4](#44-arrays)); as a [`ShardedArray`](../../spec/zarrify.md#type-shardedarray) when the level shards its strips ([§4.5](#45-strips)) |
| `<L>/c/<coords>` | chunk | [`TiffChunk`](#type-tiffchunk) | a tile or strip of a plane of level `L`, present when its byte count is more than 0 ([§4.4](#44-arrays), **Chunks**; [§7.3](#73-chunks)); of a level that shards its strips, a [`Shard`](../../spec/zarrify.md#type-shard) of them, present when one of them is |
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node of an input read as a store ([§7.4](#74-several-files)), when it has source metadata: `{"empty": E}`, present when a file read is empty ([§13](#13-the-sources-bytes)) |
| `refkv_source/file` | object | [the reference `(0, 0, Z)`](#table-source) | a file input's bytes, whole, `Z` its size; present when `Z` is not 0 ([§13](#13-the-sources-bytes)) |
| `refkv_source/objects/<k>` | object | [the reference `(i, 0, s)`](#table-source) | of an input read as a store, each file read whose size is not 0 and that no other entry references whole, `k` its key escaped ([§13](#13-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<L>` | the level's index, from 0, in decimal |
| `<coords>` | the chunk's coordinates, in decimal, one key segment each: `<t>/<c>/<z>/<row>/<column>`, `t`, `c` and `z` each only for the axes present, then the tile row and column, or the strip index and 0 (so it stands for two to five segments) |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with the source
metadata of [§5](#5-source-metadata) as the member `"tiff"`, and so does `refkv_source` when it
has source metadata, of an input read as a store ([§13](#13-the-sources-bytes)). Its CMO is:

```json
{
  "uuid": "48e9ac4e-1156-4a62-955e-20467d9c2700",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/tiff/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/tiff/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a TIFF source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO, with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"48e9ac4e-1156-4a62-955e-20467d9c2700"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/tiff/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-tiff-v<N>/formats/tiff/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/tiff/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-tiff-v<N>/formats/tiff/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a TIFF source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, and what the URLs of each name, are those of
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**.

## 2. The source

The file is a TIFF (magic 42) or BigTIFF (magic 43), in either byte order.
Its **IFDs** are the image file directories of its **main chain**, which
starts at the header's first-IFD offset and ends at a next-IFD offset of 0,
and, for each of them, its **SubIFDs**: the IFDs whose offsets its
`SubIFDs` tag (330) lists, in order, and theirs in turn. Main-chain IFDs
are at **depth** 0 and the SubIFDs of an IFD at depth `d` at depth `d + 1`,
to at most depth 4, a budget ([§7.1](#71-reading)). (A SubIFD's next IFD is not
part of the source.) The main chain MUST have at least one IFD. **IFD 0**
is the first IFD of the main chain. Of duplicate tags in an IFD, the first
is used.

The layout uses these tags (absent tags take the defaults shown); field
types and counts are as the profile checks them
([§7.1](#71-reading)):

| tag | name | kind | default |
|---|---|---|---|
| 256, 257 | ImageWidth, ImageLength | scalar | required |
| 258 | BitsPerSample | array | 1 (TIFF 6.0) |
| 259 | Compression | scalar | 1 |
| 262 | PhotometricInterpretation | scalar | none (required for JPEG with 3 samples, [§4.3](#43-data-types-and-codecs)) |
| 266 | FillOrder | scalar | 1 |
| 270 | ImageDescription | text | none |
| 273, 279 | StripOffsets, StripByteCounts | array | required for images in strips, and for tiled images with neither TileOffsets nor TileByteCounts |
| 277 | SamplesPerPixel | scalar | 1 |
| 278 | RowsPerStrip | scalar | 2^32 − 1 |
| 284 | PlanarConfiguration | scalar | 1 |
| 317 | Predictor | scalar | 1 |
| 322, 323 | TileWidth, TileLength | scalar | none (an IFD with both is tiled) |
| 324, 325 | TileOffsets, TileByteCounts | array | none (a tiled image with neither has its tiles in StripOffsets and StripByteCounts; one with either requires both) |
| 330 | SubIFDs | array | none |
| 282, 283 | XResolution, YResolution | scalar | none |
| 296 | ResolutionUnit | scalar | none (2 for TIFF, but see [§4.4](#44-arrays)) |
| 339 | SampleFormat | array | 1 |
| 347 | JPEGTables | bytes | none |
| 530 | YCbCrSubsampling | array | `[2, 2]` (TIFF 6.0) |
| 65007, 65008, 65009 | EER skip, horizontal and vertical bits | scalar | 7, 2, 2, read only for Compression 65002, and absent when not of an unsigned integer type ([§4.3](#43-data-types-and-codecs)) |

**Format.** An IFD's **format** is the tuple (BitsPerSample, SamplesPerPixel,
SampleFormat, PlanarConfiguration, Compression, Predictor). Computing it
requires:

- BitsPerSample, when the tag is present with at least one value, all equal and at least 1;
- SamplesPerPixel at least 1;
- SampleFormat values all equal (when the tag is present it MUST have at
  least one value).

When SamplesPerPixel is 1, PlanarConfiguration is taken as 1. Otherwise it
MUST be 1 or 2. When Compression is 7, the format also includes
PhotometricInterpretation (absent counts as a value of its own). Counts of BitsPerSample and SampleFormat are not otherwise
checked. If any of these fails, the input is rejected. Formats are computed
for IFD 0 (always, even when it is not a plane), for every IFD that becomes
a plane or a level ([§4.1](#41-planes), [§4.2](#42-pyramid-levels)), and for every candidate of the level scan
([§4.2](#42-pyramid-levels)).

**Size.** An IFD that becomes a plane or a level, or is a candidate of the
level scan, MUST have ImageWidth and ImageLength, and both MUST be at least
1. An IFD is **tiled** if it has TileWidth and TileLength, the size of a tile. Its **tile
tables** are its TileOffsets and TileByteCounts, or, in an IFD with neither, its StripOffsets
and StripByteCounts: some writers list a tiled image's tiles under the strips' tags, and libtiff
and tifffile read them there. A tiled one ([§4.2](#42-pyramid-levels)) MUST have both of its
tile tables (so one with TileOffsets or TileByteCounts and not the other is rejected, whatever
StripOffsets and StripByteCounts it has), with TileWidth and TileLength at least 1. An IFD that
is not tiled is **in strips**, whatever TileOffsets and TileByteCounts it has, and MUST have
StripOffsets and StripByteCounts and a RowsPerStrip of at least 1 when it becomes a plane or a
level ([§4.5](#45-strips)).

## 3. OME-XML

If IFD 0's ImageDescription has field type ASCII (2), let `D` be its bytes up
to the first NUL. If `D` is valid UTF-8 and the tag scan below finds a start
tag named `OME` in it, `D` is the **OME-XML**, and `X` is its text.

**Tag scan.** `X` is read as a sequence of tags, not as a validated XML
document, in one left-to-right scan: at each `<`, a skipped section (1) if
one starts there, else a tag (2) if the grammar matches, else text; the
scan continues after whichever was found. So a `<!--` inside a tag's
attribute value is part of the value, not a comment.

1. **Skipped sections:** scanning from the start, the first of these to
   begin at each point is skipped, up to and including its end:

   | section | from | to |
   |---|---|---|
   | comment | `<!--` | the next `-->` |
   | CDATA section | `<![CDATA[` | the next `]]>` |
   | processing instruction | `<?` | the next `?>` |
   | other declaration | `<!` | the next `>` |

   The search for the end starts after the whole start marker (so `<!-->`
   does not end itself). A section without an end runs to the end of `X`.
2. **Tags:** outside skipped sections, a tag is a match of this grammar
   starting at a `<` (whitespace and digits as in [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic)):

   ```
   tag    = "<" ["/"] qname *(ws1 attr) [ws] ["/"] ">"
   qname  = [name ":"] name
   name   = 1*(ASCII letter / digit / "_" / "." / "-")
   attr   = aname [ws] "=" [ws] ( DQUOTE *(not DQUOTE) DQUOTE / "'" *(not "'") "'" )
   aname  = 1*(any character except whitespace, "=", "/", ">", DQUOTE, "'", "<")
   ws     = 1*whitespace ; ws1 is the same
   ```

   A `<` where the grammar does not match is text. Scanning continues after
   the end of each tag.
3. A tag is a **start tag** if it does not begin with `</`, and an **end
   tag** if it does. It is **self-closing** if it ends with `/>`. Its
   **name** is the last `name` of its `qname`, without the namespace prefix.
   Attribute names are compared exactly. Of duplicate attribute names in a
   tag, the first is used.
4. **Attribute values** have references decoded: the five XML predefined
   entities (`&lt;` `&gt;` `&amp;` `&quot;` `&apos;`), and numeric character
   references (`&#` digits `;` or `&#x` hex digits `;`) that denote a Unicode
   scalar value other than U+0000. Anything else, including other entity
   references and references to U+0000, surrogates or values above
   U+10FFFF, is left as it is. Whitespace is not normalized.

From `X` the zarrifier uses:

| tag | which | what it gives |
|---|---|---|
| `Image` | the first start tag | its `Name` attribute (the image name) |
| `Pixels` | the first start tag | its attributes `SizeZ`, `SizeC`, `SizeT` and `DimensionOrder`; `PhysicalSizeX/Y/Z` and `PhysicalSizeX/Y/ZUnit` |
| `Plane` | the first start tag after that `Pixels` start tag and before the first `Pixels` end tag after it whose `TheZ`, `TheC` and `TheT` are each absent or `0` (as integer attributes) | its `PositionX`, `PositionY`, `PositionXUnit` and `PositionYUnit` (the stage position of the plane) |
| `Channel` | the start tags after that `Pixels` start tag and before the first `Pixels` end tag after it (or the end of `X`), in order | the `Name` and `Color` attributes of the first 64 (the channel names and colors of `omero`, [§4.4](#44-arrays)) |
| `TiffData` | the start tags after that `Pixels` start tag and before the first `Pixels` end tag after it (or the end of `X`), in order; if the `Pixels` start tag is self-closing, there are none | its attributes `IFD`, `FirstZ`, `FirstC`, `FirstT` and `PlaneCount` |
| `UUID` | for each `TiffData` that is not self-closing, the first `UUID` start tag after it and before the next `TiffData` end tag, `TiffData` start tag or `Pixels` end tag | its `FileName` attribute, and its **text**: empty if it is self-closing; otherwise the characters of `X` from the end of the `UUID` tag to the start of the next tag, with skipped sections (including the content of CDATA sections) removed, references decoded as in attribute values, and leading and trailing whitespace removed |

Without a `Pixels` start tag, every `Pixels` attribute is absent and there
are no `TiffData` tags.

**Values.**

| attributes | value |
|---|---|
| **Integer attributes** (`SizeZ`, `SizeC`, `SizeT`, `First*`, `IFD`, `PlaneCount`; `SizeX` and `SizeY` are not used) | the whole value MUST be one or more digits, optionally preceded and followed by whitespace, and at most 2^53 − 1. `SizeZ`, `SizeC`, `SizeT` and `PlaneCount` MUST be at least 1. Otherwise the input is rejected |
| **`PositionX`, `PositionY`** | like `PhysicalSize*` below, but any finite value counts (zero and negative too); the unit has no default (OME's default, "reference frame", is not a length) |
| **`PhysicalSize*`** | a value counts as present only if the whole value (with no whitespace) matches `[+-]?([0-9]+(\.[0-9]*)?\|\.[0-9]+)([eE][+-]?[0-9]+)?` and its value is finite and positive. Otherwise it is treated as absent |
| **`DimensionOrder`** | MUST be `XY` followed by a permutation of `ZCT`, or the input is rejected |
| **Unit attributes** | matched exactly (by code points) against [§11](#11-units) |

The OME-XML's other content (for example `Interleaved`) is not used: the
TIFF tags decide.

## 4. The image

### 4.1 Planes

Let `spp` be IFD 0's SamplesPerPixel. Without OME-XML there is one plane,
IFD 0, except that IFD 0 of EER (Compression 65000, 65001 or 65002) has one plane per main-chain IFD of
its width, length, tiling and format, in chain order, along `t` (`SizeT` is their count): an EER file
is a stack of frames; and except that an ImageJ hyperstack has the planes its description gives,
below. With OME-XML:

- `SizeZ` and `SizeT` default to 1; `SizeC` defaults to `spp`.
- If `spp > 1`: `SizeC` 1 is read as `spp`; any other `SizeC ≠ spp` is
  rejected (several RGB channels are not supported). Channels are then the
  samples, and there is one plane per (z, t).
- If `spp = 1`, there is one plane per (z, c, t).

Let `Cp` be 1 if `spp > 1`, else `SizeC`. Planes have positions (z, c, t)
with `z < SizeZ`, `c < Cp`, `t < SizeT`; the plane count is
`SizeZ × Cp × SizeT`, at most 100000: that is a budget, `tiff.max_planes`, which a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)), and past it the input is refused with a budget error naming it. Planes are mapped to main-chain IFDs (by their index
in the main chain, IFD 0 being index 0) by the `TiffData` elements, in
document order (with one implicit `TiffData` without attributes if there
are none):

- **Multi-file datasets:** a `TiffData` with a `UUID` names the file
  identified by the `UUID`'s `FileName` if it has one, else by its text (two
  identifiers are the same file only if they are equal strings). If the
  `TiffData` elements name more than one distinct file, their planes lie in
  those files ([§7.4](#74-several-files)). Otherwise `UUID`s are ignored, so a
  file that names itself is accepted, and a `TiffData` without a `UUID` names
  no file.
- **Coverage:** a `TiffData` starts at position (`FirstZ`, `FirstC`,
  `FirstT`) (each default 0, and each MUST be less than `SizeZ`, `Cp`,
  `SizeT` respectively, else the input is rejected) and IFD index `IFD`
  (default 0). It covers `PlaneCount` planes. `PlaneCount` defaults to the
  plane count when it is the only `TiffData` and has no `IFD` attribute, and
  to 1 otherwise.
- **Stepping:** successive planes step through positions in
  `DimensionOrder` (default `XYZCT`; the letters after `XY` are fastest
  first, with sizes `SizeZ`, `Cp`, `SizeT`) and through consecutive IFD
  indices. Planes past the last position are ignored: with `P` the plane
  count and `L` the start position's index in that order (`L = a + A × (b
  + B × c)` for the letters after `XY` with positions `a`, `b`, `c` and
  sizes `A`, `B`), a `TiffData` covers `min(PlaneCount, P − L)` planes.
- **Cost:** the planes covered, summed over all `TiffData` elements, MUST
  be at most `4 × P + 1000`, else the input is rejected (so that a short
  document cannot step through many more planes than the image has).
- A plane mapped twice takes the later mapping.

After all `TiffData` elements are applied, every plane MUST be mapped to an
existing main-chain IFD, else the input is rejected. (An index past the
chain that a later mapping replaces is not an error.)

**ImageJ hyperstacks.** Without OME-XML, an IFD 0 whose ImageDescription ([§2](#2-the-source)) starts
with `ImageJ=` and has a line `images=N`, `N > 1`, makes the file an **ImageJ hyperstack** of `N`
planes (a Micro-Manager stack file, [§7.5](#75-micro-manager-stacks), is read as one whatever its
description says). The description's lines `frames=`, `channels=` and `slices=` (each an integer; 1
without its line, but `slices` is `N` when none of the three has a line) are `SizeT`, `SizeC` and
`SizeZ`, and MUST multiply to `N`; with `spp > 1` the channels are the samples, so `channels` MUST
be 1 (an RGB stack ImageJ writes has no `channels` line). `N` is at most 100000, the budget
`tiff.max_planes` of the OME-XML's plane count above. ImageJ orders
its planes channels first, then slices, then frames: the plane at (z, c, t) is ImageJ's plane
`p = (t × SizeZ + z) × Cp + c`. The planes lie in one of two layouts, and any other main-chain
length is rejected:

- **One IFD a plane:** the main chain has `N` IFDs, and plane `p` is main-chain IFD `p` (each
  MUST have IFD 0's size, tiling and format, [§4.2](#42-pyramid-levels)).
- **One IFD:** the main chain has one IFD, and the planes after the first follow its strips, with
  no IFD of their own, as ImageJ writes a stack of more than 4 GB (and tifffile one with
  `truncate`). IFD 0 MUST have no SubIFDs, be in strips with Compression 1, and its strips MUST
  each hold exactly their rows (`rows × B` bytes, [§4.5](#45-strips)) and each start where the one
  before it ends. With `P` the bytes of its strips in all, strip `k` of plane `p` is the
  `StripByteCounts[k]` bytes at `StripOffsets[k] + p × P`, and `StripOffsets[0] + N × P` MUST be
  at most the file's size. Every plane has IFD 0's strips, joined and padded as IFD 0's are
  ([§4.5](#45-strips)).

### 4.2 Pyramid levels

- If IFD 0 has SubIFDs, there are `1 + s` levels, where `s` is IFD 0's
  SubIFD count: level 0 is the planes' IFDs, and level `k ≥ 1` is, for every
  plane, its IFD's `k`-th SubIFD. A plane IFD with fewer than `s` SubIFDs
  rejects the input.
- Otherwise level 0 is the planes. Without OME-XML, the later main-chain
  IFDs are scanned in order. An IFD that is tiled is a
  **candidate**: its format and size are checked as [§2](#2-the-source) says (a failure
  rejects the input). A candidate becomes the next level if it has IFD 0's
  format and is strictly smaller in both width and length than the last
  level. Other IFDs, and other candidates, are skipped. This finds the
  pyramids of Aperio SVS files, whose stripped thumbnails, labels and macros
  are skipped. (A tiled image of the right format that is not part of the
  pyramid would be taken as a level.)

Within a level, all planes MUST have the same width, length, tiling (tiled with the same
tile size, or in strips with the same rows per strip, [§4.5](#45-strips)) and format. Every
image of every level MUST have IFD 0's format. (The level scan above takes tiled images only;
planes and SubIFD levels may be in strips.) Without OME-XML and SubIFDs, when IFD 0 is in
strips, a later main-chain IFD that is not a level and has IFD 0's width, length and format
(a stack of pages without an ImageJ description, [§4.1](#41-planes)) rejects the input: its planes
have no mapping, and the image would show only the first. (A later IFD whose format cannot be computed,
or whose values do not load, does not have IFD 0's. A tiled IFD 0 keeps the rule it had before
images in strips had a layout: its later pages of its size are not read as planes.)

### 4.3 Data types and codecs

The data type is `uint`, `int` or `float` (SampleFormat 1, 2, 3) followed by
BitsPerSample, which MUST be 8, 16, 32 or 64 (32 or 64 for `float`). Samples may also be **packed**,
of BitsPerSample 1 with the data type `uint8`, or 12 with `uint16`, and SampleFormat 1.

| Compression | Predictor | codecs ([§9](#9-arrays)) |
|---|---|---|
| 1 | 1 | bytes |
| 5 (LZW) | 1 | bytes, `refkv.tiff_lzw` |
| 5 (LZW) | 2 | `imagecodecs_delta`, bytes, `refkv.tiff_lzw` |
| 5 (LZW) | 3 | `imagecodecs_floatpred`, `refkv.tiff_lzw` |
| 8, 32946 (Deflate) | 1 | bytes, `numcodecs.zlib` |
| 8, 32946 (Deflate) | 2 | `imagecodecs_delta`, bytes, `numcodecs.zlib` |
| 8, 32946 (Deflate) | 3 | `imagecodecs_floatpred`, `numcodecs.zlib` |
| 50000 (zstd) | 1 | bytes, zstd |
| 50000 (zstd) | 2 | `imagecodecs_delta`, bytes, zstd |
| 50000 (zstd) | 3 | `imagecodecs_floatpred`, zstd |
| 33003, 33004, 33005, 34712 (JPEG 2000) | any | imagecodecs_jpeg2k |
| 7 (JPEG) | 1 | imagecodecs_jpeg |
| 34887 (LERC) | 1 | `imagecodecs_lerc` |
| 34925 (LZMA) | 1 | bytes, `imagecodecs_lzma` |
| 34925 (LZMA) | 2 | `imagecodecs_delta`, bytes, `imagecodecs_lzma` |
| 34925 (LZMA) | 3 | `imagecodecs_floatpred`, `imagecodecs_lzma` |
| 50001 (WebP) | 1 | `{"name": "imagecodecs_webp", "configuration": {"hasalpha": h}}` |
| 50002 (JPEG XL) | 1 | `imagecodecs_jpegxl` |
| 32773 (PackBits) | 1 | bytes, `imagecodecs_packbits` |
| 4 (CCITT Group 4) | 1 | `imagecodecs_ccittfax4` |
| 65000, 65001, 65002 (EER) | 1 | `{"name": "imagecodecs_eer", "configuration": {"shape": [h, w], "skipbits": s, "horzbits": a, "vertbits": b}}` |

Anything else is rejected. JPEG (Compression 7) additionally requires
BitsPerSample 8, SampleFormat 1, and either SamplesPerPixel 1, or
SamplesPerPixel 3 with PlanarConfiguration 1 and PhotometricInterpretation
2 (RGB) or 6 (YCbCr); otherwise the input is rejected. (Old-style JPEG,
Compression 6, is rejected.)

**Packed samples.** Packed samples have `{"name": "imagecodecs_packints", "configuration":
{"bitspersample": BitsPerSample, "runlen": n}}` in the place of `bytes`, `n` the samples of a chunk's row:
its width, times SamplesPerPixel when interleaved. Their bits run most significant first and a row
starts on a whole byte, in either byte order (TIFF 6.0 and libtiff, for whichever byte order the
file has), so the codec has no `endian`, and the chunk's bytes are `ceil(n × BitsPerSample / 8)` bytes a
row. A sample of 1 bit decodes to 0 or 1, what it holds, PhotometricInterpretation (0, WhiteIsZero, or
1, BlackIsZero) telling which is white. They MUST be uncompressed, LZW, Deflate, zstd or PackBits (and
CCITT and EER, which are their own codecs below), with Predictor 1, which libtiff does not apply to them.
`refkv.tiff_lzw` then takes a chunk's size in samples for the size it decodes up to, which is more than
the stream holds, so it reads the whole stream.

**PackBits**, TIFF 6.0 §9's run-length coding (`imagecodecs_packbits`, not the zarr-extensions codec
`packbits`, which packs bits), is one stream a tile or strip, with no predictor.

**CCITT.** Compression 4 is one T.6 stream a tile or strip, which requires BitsPerSample 1 and SamplesPerPixel 1.
It decodes to a sample of 1 for a coded black run and 0 for a white one, as an uncompressed bilevel
image holds them. Compression 2 and 3 are rejected.

**EER**, Electron Event Representation, requires BitsPerSample 1 and SamplesPerPixel 1, of `s`, `a`
and `b` bits: 8, 2, 2 for Compression 65000; 7, 2, 2 for 65001; and tags 65007, 65008 and 65009 for 65002.
`[h, w]` is the level's chunk's rows and columns, one shape for every chunk, so a level in strips whose
last is short is rejected, and every IFD of every level MUST have IFD 0's bits. It decodes a frame's
events to one bit a pixel, and has no super-resolution (`superres` is left out, as 0).

**LERC** is one LERC stream a tile or strip, which holds its own type and shape; a stream
in Deflate or zstd, as LercParameters (tag 50674) records, is one the codec finds without being
told. Pixels a stream's mask leaves out decode to the codec's values, as tifffile reads them. LERC
has no 64-bit integers, which are rejected. **LZMA** is an xz stream of the bytes. **WebP** requires
BitsPerSample 8, SampleFormat 1, PlanarConfiguration 1, and SamplesPerPixel 3 or 4; `h` is `true` for
4, since a WebP stream may leave out an alpha channel that is all opaque, and would otherwise decode
to 3 samples, and `false` for 3. **JPEG XL** requires SampleFormat 1 with BitsPerSample 8 or 16, or
SampleFormat 3 with BitsPerSample 32. Otherwise the input is rejected.

`{"name": "refkv.tiff_lzw"}`, refkv's own codec (imagecodecs-zarr's `imagecodecs_lzw` reads the
whole stream, which the next sentences rule out), has no configuration: each chunk is one TIFF
LZW stream (TIFF 6.0 §13: codes packed most significant bit first, with the
"early change" every TIFF writer uses), which decodes to the chunk's bytes
as `bytes` reads them. A decoder reads the stream until its output reaches
the chunk's size and no further, as TIFF readers decode a tile into a buffer
of its size: some scanners write a tile's end-of-information code one bit
too narrow (a reader at the right width sees code 514, one more table entry,
or an invalid code), so a decoder that reads the whole stream overruns the
tile by a few bytes or fails; a chunk whose stream ends before the chunk's
size is malformed.

**Predictor.** Predictor 2, horizontal differencing (TIFF 6.0 §14), with an integer data type
(SampleFormat 1 or 2) puts `{"name": "imagecodecs_delta", "configuration": {"axis": a, "dist":
1}}` ([§9](#9-arrays)) before `bytes`, `a` being the index of `x`
in stored order: `n − 1` for an array of `n` axes, or `n − 2` when `transpose` comes first. Within
each row of a tile or strip, the writer stored each sample less the same sample of the pixel
before it, in the data type's arithmetic (modulo 2^BitsPerSample), so that the decompressed
bytes are differences, and the codec sums them back along `x`, each sample apart. GDAL, libtiff
and tifffile write it with LZW, Deflate, zstd and LZMA.

Predictor 3, the floating-point predictor (Adobe's [TIFF Technical Note
3](http://chriscox.org/TIFFTN3d1.pdf)), with a `float` data type
(SampleFormat 3) puts `{"name": "imagecodecs_floatpred", "configuration": {"axis": a, "dist": 1}}`
([§9](#9-arrays)) in place of `bytes`, `a` being the index of `x` in
stored order, as above. Within each row of a tile or strip, the writer gathered the most significant
bytes of the row's values, then their next bytes and so on, and stored each byte less the same byte
of the sample before it along `x`, modulo 256. These bytes do not depend on the file's byte order, so
the codec has no `endian`. Interleaved samples have `dist` 1 too: the codec takes the axis after
`a` for a pixel's samples and differences each with the same sample of the pixel before. (A `dist`
of the sample count is not what they need, and imagecodecs refuses one of 3.) GDAL, libtiff and
tifffile write it with LZW, Deflate, zstd and LZMA.

Any other Predictor rejects the input, but for JPEG 2000, whose streams do not use it, and so
do:
- Predictor 2 with a `float` data type, whose values a writer differences as integers of their
  bits (libtiff does), which no codec of [§9](#9-arrays) sums back,
  and Predictor 3 with an integer data type, which libtiff does not write;
- Predictor 2 or 3 with Compression 1, which libtiff stores without differencing (it applies a
  predictor only inside a compression's coder) and tifffile does not write, so that readers
  disagree on what the bytes hold;
- Predictor 2 or 3 with JPEG (Compression 7), whose stream does not use it.

The codecs read the bytes of a tile as they are, filled from each byte's
most significant bit (FillOrder 1), and decode samples at full resolution.
So, for every IFD that is a plane or a level:
- when Compression is 1, 4, 5, 8, 32773, 32946, 34887, 34925, 50000, 50001, 50002, 65000, 65001 or 65002, FillOrder MUST be 1;
- when PhotometricInterpretation is 6 (YCbCr) and Compression is neither 7
  nor JPEG 2000 (whose streams hold their own sampling), YCbCrSubsampling
  MUST be present and exactly `[1, 1]` (absent, it is TIFF 6.0's default
  `[2, 2]`).

Otherwise the input is rejected. `bytes` has `endian` from the TIFF's byte order
(when the data type is larger than 1 byte). When `spp > 1` and
PlanarConfiguration is 1 (interleaved), `transpose` comes first, for every
compression including JPEG 2000.

### 4.4 Arrays

The hierarchy is one image at the root ([§10](#10-images)), with one array per level at
path `"<level>"`. The **channel count** is `SizeC` after [§4.1](#41-planes), or `spp`
without OME-XML. The axes, in this order, and along each, a level's shape and chunk shape and
the image's scale (level `L` has width `WL` and length `HL`, level 0 width `W0` and length
`H0`):

| axis | present when | shape | chunk shape | scale of level `L` | unit |
|---|---|---|---|---|---|
| `t` | `SizeT > 1` | `SizeT` | 1 | 1 | none |
| `c` | the channel count is more than 1 | the channel count | `spp` if interleaved, else 1 | 1 | none |
| `z` | `SizeZ > 1` | `SizeZ` | 1 | `PZ` | `z`'s (**Pixel size**) |
| `y` | always | the level's length `HL` | the level's TileLength; for a level in strips, its chunk rows `R′` ([§4.5](#45-strips)) | `PY × (H0 / HL)` | `y`'s (**Pixel size**) |
| `x` | always | the level's width `WL` | the level's TileWidth; for a level in strips, `WL` | `PX × (W0 / WL)` | `x`'s (**Pixel size**) |

Levels may differ in tile size, and one may be tiled and another in strips. The chunk grid is
the regular grid of that chunk shape, a short last chunk padded, or, for a level whose short last
strip cannot be padded, the `rectilinear` grid ([§4.5](#45-strips)). (In a scale, the division is
computed first.)

<a id="type-tiffarray"></a>**`TiffArray`**, level `L`'s `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | each present axis's shape, above |
| `data_type` | string | required | from [§4.3](#43-data-types-and-codecs) |
| `chunk_grid` | object | required | regular, its chunk shape each present axis's chunk shape, above; or `rectilinear` ([§4.5](#45-strips)) |
| `codecs` | array of object | required | from [§4.3](#43-data-types-and-codecs): `transpose` first when `spp > 1` and PlanarConfiguration is 1, then the codecs of the Compression's and Predictor's row |
| `dimension_names` | array of string | required | the axes present, above |
| `attributes` | object | required | `{}` |

- **Pixel size.** `PX`, `PY`, `PZ` and the units of `x`, `y`, `z` come from
  the first of these that applies:
  1. **OME-XML:** `PX`, `PY`, `PZ` are `PhysicalSizeX/Y/Z`, and `x`, `y`, `z`
     have the unit ([§11](#11-units)) of `PhysicalSizeXUnit` etc. (default `µm`), each
     only when that `PhysicalSize` is present.
  2. **Aperio:** IFD 0 has an ImageDescription of type ASCII whose bytes up
     to the first NUL start with `Aperio` and are valid UTF-8. Its fields are
     the parts of that text between `|` characters; a field `name = value`
     is split at its first `=`, with whitespace around each part removed, and
     of fields with the same name the first is used. A field named `MPP`
     whose value is a
     present decimal (as `PhysicalSize*`, [§3](#3-ome-xml)) gives `PX = PY` = that
     value, and `x`, `y` the unit `micrometer`.
  3. **Resolution tags:** IFD 0 has XResolution `n / d` with `n` and `d`
     positive and a ResolutionUnit tag of 2 (inch) or 3 (centimeter):
     `PX` is `25400 / (n / d)` or `10000 / (n / d)`, with unit
     `micrometer`, if that is less than 25.4. `PY` likewise from
     YResolution. (The ResolutionUnit default is not used, and neither is a
     pixel of 25.4 µm or more, 1000 dpi or less: a resolution of 72, 96 or
     300 dpi is the one photo and document software writes, not a pixel
     size.)

  Otherwise `PX`, `PY`, `PZ` are 1 with no unit. `t` and `c` have no unit.
- **Position.** The image has a translation ([§11](#11-units)), the same at every level,
  when `x` and `y` have units and either of these gives one:

  | from | when | translation |
  |---|---|---|
  | the OME-XML's `Plane` | it has `PositionX` and `PositionY` with units that are lengths ([§11](#11-units)) | their values converted to the units of `x` and `y` are the center of the image |
  | the Aperio description, without OME-XML | it has fields `Left` and `Top` (millimeters, the scanned area's top-left on the slide) whose values are present decimals or zero | `x = Left × 1000`, `y = Top × 1000` (micrometers) |
- **Name:** the OME `Image` name, if present and not empty.

**omero.** When the channel count is at most 64 and every channel has a window
(below), `M` has `"omero"`, an [`Omero`](#type-omero), next to
`multiscales`, with one [`TiffOmeroChannel`](#type-tiffomerochannel) per channel (one when
there is no `c` axis). Otherwise `M` has no `"omero"` member: with more channels, so that
the root does not grow with the channel count; with a channel of a `float` data type
([§4.3](#43-data-types-and-codecs)) whose window is not sampled, because a channel's
`window` is required and a float type has no range to give it. Let channel `c`'s **name**
be the `Name` of the `c`-th `Channel` ([§3](#3-ome-xml)) when present, not empty and at
most 256 bytes.

<a id="type-tiffomerochannel"></a>**`TiffOmeroChannel`**, an
[`OmeroChannel`](#type-omerochannel):

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | with `spp > 1` (the channels are the samples, `spp` of them), sample `s`'s label (below), following channel 0's name and a space, when it has one; with `spp = 1`, channel `c`'s name, else `C<c>` |
| `color` | string | required | with `spp > 1`, sample `s`'s color (below); with `spp = 1`, the `c`-th `Channel`'s `Color` when that is an integer from −2^31 to 2^31 − 1 (an optional `+` or `-` sign and digits, whitespace around allowed), OME's signed 32-bit `RRGGBBAA`: its top 24 bits as six uppercase hex digits `RRGGBB`. Otherwise `FFFFFF` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | required | the channel's **window** (below) |

With `spp > 1`, the samples' labels and colors:

| samples | sample `s` | label | color |
|---|---|---|---|
| decode to RGB (PhotometricInterpretation 2, or 6 with Compression 7, whose stream the codec decodes to RGB) | 0, 1 and 2 | `R`, `G` and `B` | `FF0000`, `00FF00`, `0000FF` |
| decode to RGB | every other | `S<s>` | `FFFFFF` |
| do not decode to RGB | every | `S<s>` | `FFFFFF` |

Every channel has `"active": true` and a **window**. A TIFF records
no display range (SMinSampleValue and SMaxSampleValue, when present,
are the data's extremes, not a display setting), so the window is
sampled from the data, as refkv's demo samples a contrast range, when
the samples do not decode to RGB (above) and Compression is 1, 5, 8 or
32946, whose chunks refkv decodes (LZW as [§4.3](#43-data-types-and-codecs) says, into
the chunk's size, Predictor 2's differences summed back as `imagecodecs_delta` does, and
Predictor 3 undone as `imagecodecs_floatpred` does; it does not decode JPEG, JPEG 2000 or zstd):
1. Channel `c`'s **sampled chunk** is the chunk of the last level (the
   coarsest) with coords: along `t`, 0; along `c`, the chunk holding
   channel `c` (`c`, or 0 when interleaved); along `z`, `y` and `x`, the
   chunk holding index `floor(n / 2)`, `n` the axis' length. A chunk
   that is absent, or whose bytes, encoded or decoded, are more than
   2^26, is not sampled.
2. Its **values** are the chunk's bytes decoded by the codecs, which
   MUST give exactly the chunk's size (else the chunk is not sampled),
   as values of the data type: channel `c`'s (of each pixel's `spp`
   values, the `c`-th, when interleaved), at the rows and columns inside
   the array (an edge tile's padding past the image, and a padded last chunk's rows, are left out),
   leaving out those equal to the fill value 0 (in a coarse level they
   are mostly the area outside the acquired region) and, of a float
   type, those that are not finite.
3. Of the `m` values in ascending order, `start` is the one at index
   `floor(m × 5 / 100)` and `end` the one at
   `min(m − 1, floor(m × 999 / 1000))`, the 5th and 99.9th percentiles;
   `min` and `max` are the type's least and greatest values for `uint`
   and `int`, and the least and greatest of the values for `float`.
   When `m` is 0 or `start` equals `end`, there is no sampled window.

A channel without a sampled window (RGB samples, which a window per
sample would tint; another compression; no sampled chunk or window)
has, for `uint` and `int`, the window of the type's whole range,
`{"min": lo, "max": hi, "start": lo, "end": hi}` with `lo` and `hi` the
type's least and greatest values (0 and 255 for `uint8`, −32768 and
32767 for `int16`), packed samples ([§4.3](#43-data-types-and-codecs)), which have no sampled window,
that of their bits (0 and 1, or 0 and 4095), and for `float` none. An integer type's values are
JSON integers; a float type's are JSON numbers, a `float32` value
converted exactly to a double.

The members are written in the order label, color, active, window, and
the window's in the order min, max, start, end.

**Chunks:** for each plane (t, c, z) of a level, its IFD's tiles (or strips) are numbered
`k = s × T + j`, where `T` is the number of tiles (strips) per sample plane
(`ceil(H/TileLength) × ceil(W/TileWidth)`, or `ceil(H / R)` strips, [§4.5](#45-strips)),
`j` runs row-major over the tile grid (down the strips), and `s` is the sample when `spp > 1`
and planar (else 0). Both of a tiled IFD's tile tables ([§2](#2-the-source); of an IFD in
strips, StripOffsets and StripByteCounts)
MUST have `T` times the number of sample planes values. The chunk with coords `t`, `c` (the
plane's channel, or the sample `s`, or 0 when interleaved), `z` (each only when present),
then the tile row and column (the strip index and 0), is tile (strip) `k`; of a level that joins
its strips ([§4.5](#45-strips)), the chunk with row `i` and column 0 is strips `s × T + i × m` to
`s × T + min((i + 1) × m, T) − 1`, in that order. A chunk is present when its byte count is more than 0, and absent
(the fill value) otherwise. Its bytes are the tile's or strip's (or strips'), encoded as the codecs
say (a short last chunk's, with its padding, [§4.5](#45-strips)); for JPEG, a JPEG tile is made a complete
stream with the IFD's JPEGTables and an explicit color transform for its
PhotometricInterpretation (2: RGB as stored; 6: YCbCr). For JPEG,
JPEGTables, when present, MUST be at least 4 bytes long, start with
`FF D8` and end with `FF D9`, and every present tile or strip MUST be more than 2
bytes long. Its reference is a [`TiffChunk`](#type-tiffchunk) ([§7.3](#73-chunks)). Of a level that
shards its strips ([§4.5](#45-strips)), these chunks are the array's inner chunks.

### 4.5 Strips

An IFD in strips ([§2](#2-the-source)) that becomes a plane or a level has its **rows per
strip** `R = min(RowsPerStrip, ImageLength)`, and `S = ceil(ImageLength / R)` strips per sample
plane, the last holding the remaining rows. Let `B` be the bytes of one row of a strip:
`ceil(ImageWidth × BitsPerSample / 8)`, with ImageWidth times SamplesPerPixel when the samples are
interleaved. A level
in strips has chunks of `R′` rows by the level's width ([§4.4](#44-arrays)), `m` strips each,
which are `R′ = R` and `m = 1` unless it joins them.

**Joined strips.** An uncompressed strip is its rows' bytes, nothing around them, so
consecutive strips are the rows of a larger chunk without decoding anything. Let
`M = min(floor(2^20 / (R × B)), 2^10)`, the most strips a chunk holds. A level **joins** its strips
when Compression is 1, `S` and `M` are at least 2, and every strip of every sample plane of every
IFD of the level holds exactly its rows, `rows × B` bytes. Then

- `m = ceil(S / ceil(S / M))`, the fewest chunks those limits allow, as even as whole strips allow;
- `R′ = min(m × R, ImageLength)`.

The strips of a chunk need not meet in the file ([§7.3](#73-chunks)). The limit of 2^20 bytes
bounds what a partial read costs, since a reader of a chunk reads all of it: one row of a
plane of `n` chunks costs `1 / n` of the plane, at most 2^20 bytes. The limit of 2^10 strips keeps a
chunk whose strips are all apart within the reads a reader allows a value by default
([refkv §6.7](../../spec/refkv.md#67-reader-policy), rule 5).

**Shards of compressed strips.** A strip of LZW, Deflate or zstd is a stream of its own, which the
codecs of [§4.3](#43-data-types-and-codecs) decode one at a time, so it stays one chunk, and its
level gathers those chunks in shards instead ([zarrify §2.1](../../spec/zarrify.md#21-virtual-shards)). Let
`M = min(floor(2^30 / (R × B)), 2^10)`, the most strips a shard holds. A level **shards** its strips
when Compression is 5, 8, 32946 or 50000, `S` and `M` are at least 2, and, of Deflate and zstd,
ImageLength is a multiple of `R`. Its array is then a
[`ShardedArray`](../../spec/zarrify.md#type-shardedarray) of the array this document describes:

- the inner chunks are that array's chunks, of `R` rows by the level's width, one strip each, and
  the inner codecs its codecs;
- a shard holds `K = ceil(S / ceil(S / M))` inner chunks along `y`, the fewest shards those limits
  allow, as even as whole strips allow, and 1 along every other axis, so that each sample plane of
  each plane has its own shards. The shard's rows, `K × R`, may be more than ImageLength.

Each shard's index is written from StripOffsets and StripByteCounts, with no strip read (but a short
LZW strip's, below), and a strip with no bytes is an inner chunk the shard does not hold. The limits
are not [the joined strips'](#45-strips), because they answer another question: a reader of a few
rows of a shard reads only those strips, so 2^20 bytes would bound nothing a partial read costs. The
limit of 2^10 strips is the one a joined chunk has, and also keeps a shard's reference within the
payload limit ([§1.2](../../spec/zarrify.md#12-input)) however far apart its strips are, at 16 bytes of index
and at most 20 bytes of range a strip. The limit of 2^30 bytes bounds what a reader that reads a whole
shard as one value holds at once. A level of one strip has nothing to gather.

Whether a reader makes fewer requests depends on the reader, which [zarrify
§2.1](../../spec/zarrify.md#21-virtual-shards) describes. A strip of JPEG, JPEG 2000, LERC, LZMA, WebP, JPEG XL, PackBits,
CCITT or EER keeps a chunk a strip, and so does a level of any compression but LZW whose last strip is short and not
uncompressed, as below.
So has a level of uncompressed strips with a strip that does not hold exactly its rows: a strip with
no bytes, which is the fill value, or with more or fewer bytes than its rows, whose rows the
concatenation would misplace.

When its last chunk is **short** (the level has more than one chunk and ImageLength is not a
multiple of `R′`), it is **padded** to `R′` rows, so that every chunk decodes to the chunk shape
(a Zarr reader then needs no irregular chunk grid): the bytes of its strips are followed by the
bytes that make the rows missing zero, which depend on the compression (`rows` being the
chunk's rows, and of a level that does not join, the strip's):

| Compression | padding |
|---|---|
| **1 (uncompressed)** | of a level that joins, `(R′ − rows) × B` zero bytes; of another, `R × B − n`, `n` the strip's byte count: `(R − rows) × B` when the strip holds its rows, and none when it holds `R × B` bytes or more (as a strip written with all the chunk's rows does; like any uncompressed tile or strip, one of more bytes than its chunk does not decode) |
| **5 (LZW)** | the strip's stream is read until its output reaches the strip's size (`rows × B` bytes; a stream that does not reach it, or whose code crosses it, rejects the input), and what follows (its end-of-information code, or the malformed final code of [§4.3](#43-data-types-and-codecs)) is replaced by a **tail** that continues the stream: a Clear code at the width the decoder has there, then the `(R − rows) × B` zeros as the codes 0, 258, 259, ... (each code one zero longer than the last, the entry the decoder defines on reading the previous one) and one more code for the remainder shorter than the next entry, then the end-of-information code, every code at the width the decoder has when it reads it. The chunk's bytes are the strip's bytes before the byte holding the cut, then the tail, which starts with that byte's bits before the cut |
| **another compression** (JPEG, Deflate, zstd, JPEG 2000, LERC, LZMA, WebP, JPEG XL, PackBits, CCITT) | cannot be padded: the level has the `rectilinear` grid, below; of EER, the input is rejected, since the codec's one `shape` does not decode a short strip |

With Predictor 2 or 3, the padding is the same: each padded row is differences of 0, which sum back
to zeros, since the differencing starts again at each row. (A short strip of Deflate or zstd cannot be extended without decompressing and compressing it
again, and a JPEG or JPEG 2000 stream holds its own height, so these have no padding that
references the strip's bytes.)

**A short last strip that cannot be padded.** Such a level's array has the zarr-extensions
`rectilinear` chunk grid ([§9](#9-arrays)), of chunk shapes the level's
along every axis but `y`, and along `y` a run of `S − 1` lengths `R` and one of the last strip's rows:
`[[R, S − 1], last]`, or `[R, last]` when `S` is 2. Each strip is one chunk, which decodes to
exactly its rows. A level like this does not shard (the sharding codec has no shorter inner chunk,
and readers refuse it on this grid), which costs little: a strip of one row is never
short. A strip whose stream holds more than its rows does not decode, as a tile of more bytes than
its chunk does not; zarrifying reads no strip, so it cannot tell. The reader needs zarr-python's `array.rectilinear_chunks`, as [docs/zarrify/README.md](../../docs/zarrify/README.md)
says, and TensorStore refuses this grid.

A strip padded with more than 2^22 (4194304) zero bytes
refuses the input, so that no archive holds more zeros than that; so does a short last LZW strip
whose tail would read more than 2^24 (16777216) of its bytes (its byte count, read up to the bound
of [§7.1](#71-reading)). Each is a budget, `tiff.max_padding` and `tiff.max_tail_read`
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): past one, the input is refused with a
budget error naming it when the file is parsed ([§7.6](#76-the-description)), and with the budget
raised the strip is padded. A tail whose chain of codes fills the table (code 4094, 7367041 zeros)
writes a Clear code there, as libtiff's encoder does when its table fills, so that the decoder never
defines entry 4095; the zeros left continue as a new chain. The bytes the strips are read with count towards the run's
`bytes_read` ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)) like any other read.

## 5. Source metadata

The root's source metadata `S` is a [`TiffRoot`](#type-tiffroot):

<a id="type-tiffroot"></a>**`TiffRoot`**, the root's `S` (a QPTIFF's too,
[qptiff.md §5](../qptiff/spec.md#5-source-metadata)):

| member | type | presence | value |
|---|---|---|---|
| `byte_order` | string | required | `"little"` or `"big"`: the file's byte order |
| `bigtiff` | boolean | required | `true` for a BigTIFF (magic 43), `false` for a TIFF (magic 42) |
| `files` | array of string | optional | the keys of the other files of an image across files, in the order the named file's parser found them ([§7.4](#74-several-files)); present for an input read as a store only |
| `micromanager` | object | optional | a Micro-Manager stack's summary metadata, the JSON object as the file holds it ([§7.5](#75-micro-manager-stacks)); present for such a stack only |

Everything else the file holds is in its bytes, which the hierarchy references at
`refkv_source/file`, or, for an input read as a store, its files' at `refkv_source/objects/`
([§13](#13-the-sources-bytes)).

## 6. Example

A one-plane RGB OME-TIFF at `https://example.org/image.ome.tif`, with zstd
tiles and one SubIFD level (the OME-XML is shortened here). The root's
property:

```json
{
  "profile": "tiff",
  "version": 0,
  "source": {
    "url": "https://example.org/image.ome.tif"
  },
  "tiff": {
    "byte_order": "little",
    "bigtiff": false
  }
}
```

# Part 2. The profile

The TIFF profile of [spec/zarrify.md](../../spec/zarrify.md) is [§7](#7-tiff-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 7. TIFF profile

**Signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/tiff/profile.json](../../formats/tiff/profile.json)): bytes 0–3 of `H` are `49 49 2A 00`,
`4D 4D 00 2A`, `49 49 2B 00` or `4D 4D 00 2B`. The NDPI and QPTIFF detectors
([ndpi.md §7](../ndpi/spec.md#7-ndpi-profile), [qptiff.md §7](../qptiff/spec.md#7-qptiff-profile)) and the VSI signature
([vsi.md §9](../vsi/spec.md#9-vsi-profile)) are tested first, so a file one of them matches is that profile's. A file
this signature chose, or named as `tiff` ([spec/zarrify.md §1.7](../../spec/zarrify.md#17-named-inputs-and-layouts)), is read as
TIFF's alone.

### 7.1 Reading

The input is a TIFF (magic 42) or BigTIFF (magic 43, offset size 8 and
reserved word 0), in either byte order. The NDPI profile reads its files as below, with the changes it gives
([ndpi.md §7](../ndpi/spec.md#7-ndpi-profile), [ndpi.md](../ndpi/spec.md#part-2-the-profile)); this profile makes none of them.

- **IFDs:** the zarrifier reads the chain of image file directories (IFDs)
  from the header (the **main chain**, which ends at a next-IFD offset of 0;
  it MUST have at least one IFD).
  Then, for every main-chain IFD in order, it reads the IFDs whose offsets
  that IFD's `SubIFDs` tag (330) lists, in order, and after them, each of
  their SubIFDs in turn (depth first), down to depth 4 (main-chain IFDs
  being at depth 0): that is a budget, `tiff.max_depth`, which a caller raises
  ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)), and an IFD at
  that depth with SubIFDs refuses the input with a budget error naming it
  (`budget: the IFD at <offset> leads to IFDs more than 4 levels below the
  main chain (limit "tiff.max_depth")` at the default). A
  SubIFD's next-IFD offset field MUST lie within the file but its value is
  not used or checked. (A main-chain next-IFD offset is an offset, so it
  MUST be at most 2^53 − 1.) A `SubIFDs` tag with no values means no
  SubIFDs.
- **Limits:** every IFD offset read (main chain or SubIFD) MUST be at least
  8 (16 for BigTIFF) and MUST differ from every other IFD offset read, so a
  cycle, or a SubIFD shared by two IFDs, rejects the input. At most 100000
  IFDs are read, a budget, `tiff.max_ifds`, which a caller raises
  ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): reading the 100001st refuses the input with a budget error naming
  it, which states the limit in force (`budget: more than 100000 IFDs (limit "tiff.max_ifds")` at
  the default). (The IFDs that
  other pointer tags lead to are read for the source metadata only, and
  never reject the input but past the budgets `tiff.max_depth` and
  `tiff.max_tries`:
  [the convention §5](#5-source-metadata), [source-model.md](source-model.md#which-ifds).)
- **Tags:** the tags that the convention's layout uses (the table of
  [the convention §2](#2-the-source)) are
  checked below. Every other tag is read only for the source metadata
  ([the convention §5](#5-source-metadata)),
  which never rejects the input: its field type and value are not checked.
  Of duplicate tags in an IFD, the first is used and the others are not
  checked (the source metadata keeps them).

**Checks on every IFD read.** For every tag of the convention's table
present in an IFD read (whether or not that IFD is used), without reading
its value:

- **Field type:** each tag's field type is one of these. Any other type rejects.

  | tag | field types |
  |---|---|
  | ImageDescription | may be any field type that TIFF 6.0 or BigTIFF defines (1–12, 16–18), or 13 (IFD) |
  | JPEGTables | MUST be BYTE (1) or UNDEFINED (7); its value is its bytes |
  | XResolution, YResolution | MUST be RATIONAL (5) |
  | every other tag | MUST be an unsigned integer type: BYTE (1), SHORT (3), LONG (4), IFD (13), LONG8 (16) or IFD8 (18), in either TIFF variant |
- **Count:** a scalar tag MUST have at least one value. An array tag may
  have any count; BitsPerSample and SampleFormat with no values reject
  when they are used.
- **Place:** its value MUST lie within the file (a value of more than 4
  bytes, 8 for BigTIFF: its offset plus its size is at most the file's
  size).

**Values read.** A tag's values are read only where the layout uses them
(an IFD's tables are often shared by many IFDs, and most IFDs are not
used): of a scalar tag, its first value (the only one used); of an array
tag, every value; of ImageDescription and JPEGTables, their bytes. They are
read for:

| IFDs | values read |
|---|---|
| each IFD whose SubIFDs are read (above) | its SubIFDs tag |
| IFD 0 | its ImageDescription, when its field type is ASCII (2) |
| without OME-XML, when IFD 0 is EER, every main-chain IFD | every tag of the table but the tile and strip tables, for its format ([the convention §4.1](#41-planes)), and tags 65007, 65008 and 65009 in their value fields |
| IFD 0 and every IFD that becomes a plane or a level, or is a candidate of the level scan ([the convention §4.1, §4.2](#41-planes)) | every other tag of the table but the tile and strip tables (TileOffsets, TileByteCounts, StripOffsets, StripByteCounts), which are read only for planes and levels |
| without OME-XML and SubIFDs, when IFD 0 is in strips, each later main-chain IFD that is not a level, and whose ImageWidth and ImageLength (in their value fields) are IFD 0's ([the convention §4.2](#42-pyramid-levels)), in chain order, until one has IFD 0's format | every tag of the table but the tile and strip tables, for its format |
| every IFD of a level in LZW strips whose last strip is short | the bytes of its last strip (of each sample plane), for the tail of [the convention §4.5](#45-strips): at most `3 × rows × B + 64` of them, which hold the strip's output for any stream that does not spend more than a Clear code and a literal on each byte it decodes; a stream that does not reach the strip's size within them is read as one that ends before it |

Each value read of an integer type MUST be at most 2^53 − 1 (only a LONG8
or IFD8 value can exceed it). The values of the other IFDs are not read:
for an IFD that is not used, only the field type, count and place of each
tag of the table are checked.

**Sampled chunks.** After the IFDs, the zarrifier reads the bytes of
each sampled chunk of the `omero` windows ([the convention §4.4](#44-arrays)),
the source ranges its reference names, and decodes them. These reads and
their decoding never reject the input: a chunk that does not decode is not
sampled.

### 7.2 Rejection

The input is rejected when a check of [§7.1](#71-reading) fails, and when the convention
gives it no layout: wherever the convention says that the input is
rejected, or that something MUST hold and it does not
([the convention §2–§4](#2-the-source)).

### 7.3 Chunks

Every chunk that the convention says is present
([the convention §4.4](#44-arrays)) is the
entry `<level>/c/<coords>`, but for a level that shards its strips
([the convention §4.5](#45-strips)), whose entries are its shards
([zarrify §2.1](../../spec/zarrify.md#21-virtual-shards)), each a [`Shard`](../../spec/zarrify.md#type-shard) whose
inner chunks' ranges are their references here. Tile (strip) `k`, with TileByteCounts (StripByteCounts) `n > 0`,
has the single range `(0, TileOffsets[k], n)` (`StripOffsets[k]`; for JPEG, for a short
last strip, and for strips that a level joins, see below; of plane `p` of an ImageJ stack in one
IFD, [the convention §4.1](#41-planes), `StripOffsets[k] + p × P`). Here and below, a tiled IFD's
TileOffsets and TileByteCounts are its tile tables ([the convention §2](#2-the-source)): its
StripOffsets and StripByteCounts, where it has neither. The sources are numbered by
[§1.2](../../spec/zarrify.md#12-input)'s order of first use, over the references in the order of their
keys. Besides the references and the
root's and the arrays' `zarr.json`, the archive's entries are the references to the source's
bytes, and, of an input read as a store, `refkv_source/zarr.json` when it has source metadata
([§13](#13-the-sources-bytes)).

**JPEG tiles.** A JPEG-in-TIFF tile is a JPEG stream that may omit its
tables (which are in the IFD's JPEGTables) and the color transform (which
is given by PhotometricInterpretation). Each tile's reference makes it the
complete stream that the convention's chunk holds by inserting, after the
tile's first 2 bytes (its SOI marker), the shared byte string `P`, a
[`TiffJpegPrefix`](#type-tiffjpegprefix):

<a id="type-tiffjpegprefix"></a>**`TiffJpegPrefix`**, `P`, the bytes of a data source
([§1.2](../../spec/zarrify.md#12-input)), in this order (empty but for JPEG):

| part | encoding | value |
|---|---|---|
| the Adobe marker | bytes | present for 3 samples: the 16 bytes `FF EE 00 0E 41 64 6F 62 65 00 64 00 00 00 00 T`, with transform `T` = 0 for PhotometricInterpretation 2 (the samples are RGB as stored) and 1 for 6 (YCbCr) |
| the tables | bytes | present if the IFD has JPEGTables: its bytes without the first 2 and the last 2. JPEGTables MUST then be at least 4 bytes long, start with `FF D8` and end with `FF D9` |

`n` MUST be more than 2. When `P` is empty (one sample, no JPEGTables) the
tile has the single range above; otherwise it has three ranges, the middle one `R`, a
range of the data source ([§1.2](../../spec/zarrify.md#12-input)) that holds `P`:

<a id="type-tiffchunk"></a>**`TiffChunk`**, the reference of tile (or strip) `k`, with `o =
TileOffsets[k]` and `n = TileByteCounts[k] > 0` (`StripOffsets[k]`, `StripByteCounts[k]`):

| part | range | presence | value |
|---|---|---|---|
| the tile | source range `(0, o, n)` | optional | when `P` is empty (every compression but JPEG, and JPEG with one sample and no JPEGTables), the tile is not a short last strip of LZW, and its level does not join its strips: the whole tile or strip |
| the strips | source ranges `(0, o, n)` | optional | for a chunk of a level that joins its strips ([the convention §4.5](#45-strips)): its strips in order, one range each, a range that starts where the one before it ends being merged into it, so that contiguous strips are one range |
| the zero rows | `Z`, source range `(i, 0, z)` | optional | for an uncompressed short last chunk that lacks `z > 0` bytes of its size ([the convention §4.5](#45-strips)), after its strips: the first `z` bytes of the output's zero data source `i` ([§1.2](../../spec/zarrify.md#12-input)) |
| the strip before the cut | source range `(0, o, p)` | optional | for an LZW short last strip: `p` the bytes before the cut's byte |
| the tail | `T`, a literal range | optional | for an LZW short last strip: the literal tail of [the convention §4.5](#45-strips) |
| the tile's SOI | source range `(0, o, 2)` | optional | when `P` is not empty: the tile's first 2 bytes |
| `P` | `R`, source range `(i, 0, len(P))` | optional | when `P` is not empty: the whole data source `i` that holds `P`, a [`TiffJpegPrefix`](#type-tiffjpegprefix) |
| the rest of the tile | source range `(0, o + 2, n − 2)` | optional | when `P` is not empty: the tile's bytes after its first 2 |

A short last strip thus has, when uncompressed and lacking bytes, the ranges `[(0, o, n), Z]`, and when LZW,
the ranges `[(0, o, p), T]`; a short last strip of another compression is not padded, and has the
ranges of any other strip ([the convention §4.5](#45-strips)). Of a JPEG tile, every byte of the tile is
referenced, none replaced, so the chunk holds the tile whatever its first 2
bytes are. `P` depends only on the IFD, so every tile of an IFD has the
same `P`, and IFDs with the same bytes (as several levels of a slide often
have) share one data source.

### 7.4 Several files

An image's planes may lie in several files: those its OME-XML's `TiffData` elements name
([§4.1](#41-planes)), and those of a Micro-Manager stack ([§7.5](#75-micro-manager-stacks)). The
rules are those of [spec/zarrify.md §1.9](../../spec/zarrify.md#19-sources-beside-the-input), and this is the
profile's sibling table:

| what | it says |
|---|---|
| form | on demand. A file that names one file, or none, is a file input |
| names | written: each `FileName`, with none of the optional steps (no percent-decoding, no `\`, no `..`, case kept). Derived: a Micro-Manager stack's later files, `<stem>_<n>.ome.tif` |
| probes | the document's files, all in one batch, in the order the `TiffData` elements first name them, each required: `the file "<key>" does not exist`. A Micro-Manager stack's, one at a time, from `n` = 1, while its index maps hold fewer planes than its summary says, ending at the first absent |
| identity | OME-XML: a `UUID`'s text and the `UUID` attribute of the `OME` element of the file it names, when both are there, MUST be equal. A sibling with no OME-XML records nothing to compare. Micro-Manager: every file's summary MUST have the first's `UUID`. Else: `the file "<key>" is not part of this image` |
| order | first use ([zarrify §1.2](../../spec/zarrify.md#12-input): the references in the order of their keys) |
| reads | each file as [§7.1](#71-reading) reads a TIFF, its main chain and the tags of its IFDs |

A `UUID` with a `FileName` names the file by that name, which is a written name: one that is not a
key below the file's directory is rejected, `the TiffData's file name "<name>" is not a path below
the file's directory`. A `UUID` with no `FileName` can name only the named file, when its text is
the `OME` element's `UUID`; any other is rejected, since nothing says where that file is: `a TiffData
names a file by its UUID alone (<text>), with no FileName`.

The planes are as [§4.1](#41-planes) maps them, each with its file: a `TiffData`'s `IFD` is an index
in the main chain of the file it names. Every plane's IFD MUST exist in that file. Every IFD of a
plane in another file has the size and the format the named file's first plane has
([§4.2](#42-pyramid-levels)), else: `a file of the image holds planes of another size or format`.

An image across files, and a Micro-Manager stack in any number of files:

- has one level. IFD 0 with `SubIFDs` is rejected: `an image across files with SubIFD levels is not
  supported`;
- has one strip a chunk: strips are neither joined nor sharded ([§4.5](#45-strips)), and a level in
  strips whose last strip is short is rejected: `an image across files whose strips leave a short
  last strip is not supported`.

Its `source.url` is the named file's object URL, whichever files hold the planes. Its `omero`
windows are sampled as a single file's are ([§4.4](#44-arrays)), from the chunks in whichever files
hold them.

### 7.5 Micro-Manager stacks

A **Micro-Manager stack** is what Micro-Manager's "image stack" format writes, usually as
`<name>_MMStack_Pos0.ome.tif`. Despite the name, such a file holds no OME-XML, and its planes are not
described by any TIFF tag: its own header describes them
([Micro-Manager file formats](https://micro-manager.org/Micro-Manager_File_Formats)). When no
OME-XML was found, a little-endian classic TIFF whose bytes 8–39 are these little-endian `u32`s is
one:

| bytes | field |
|---|---|
| 8–11 | `54773648` |
| 12–15 | the index map's offset `M` |
| 16–31 | the display settings' and comments' headers and offsets, not read |
| 32–35 | `2355492` |
| 36–39 | the summary's length `L` |

The summary is the `L` bytes at 40, which MUST be a JSON object. At most 2^24 (16777216) of them
are read, a budget, `tiff.max_summary`, which a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): a longer summary within the file, in a
file whose index map's header is as below, refuses the input with a budget error naming it before the
summary is read (`budget: the Micro-Manager summary at 40 is <L> bytes, more than 16777216 (limit
"tiff.max_summary")` at the default). It is read as deep as it nests within the caller's
`json_depth` (256 levels by default): a summary within its bytes' budget that nests deeper refuses the
input with a budget error naming `json_depth` (`budget: JSON nests more than 256 deep (limit
"json_depth")` at the default), whatever else it holds; within that depth, a summary with a number
not finite in binary64, an integer's too, is not one. The index map at `M` is the `u32`s
`3453623` and `N`, with `N` at least 1, and `N` entries of 5 `u32`s: channel, slice, frame, position
and an IFD's offset. A file that is not all of this, whatever its bytes 8–11, is a TIFF like any
other. The profile reads each IFD an index map names ahead of walking the main chain, a batch of
ranges rather than an IFD a request: every IFD's elements are as the chain gives them.

The array's axes are as [§4.4](#44-arrays) gives them, of sizes `SizeT`, `SizeC` and `SizeZ`, the
greatest frame, channel and slice of the index maps of all the files, plus 1. Each entry's plane is
the IFD at its offset, which MUST be in that file's main chain, else `a Micro-Manager index map names
an IFD that is not in the main chain`. Every entry of a file MUST have the position of its file's
first entry, else `a Micro-Manager file of several positions is not supported`: Micro-Manager's
default writes a file for each position, and each is an input. A plane no entry names has no chunk,
since an acquisition may be stopped or skip planes.

The stack's **expected planes** are the product of the summary's `Frames`, `Slices` and `Channels`,
each 1 when it is absent. When the named file's `N` is at least that, the input is a file input.
Otherwise it names siblings, and its later files are probed as [§7.4](#74-several-files) says; a
stopped acquisition, whose first later file is absent, therefore costs one probe. A key of the form
`<s>_<n>.ome.tif`, with `<n>` digits and `<s>` holding `_MMStack`, whose expected planes the file does
not cover, is a later file named as the input, and is rejected: `<key> is a later file of a
Micro-Manager stack: zarrify <s>.ome.tif`.

The summary's `PixelSize_um` and `z-step_um`, when they are numbers other than 0, are the scale of
`x` and `y` and of `z`, in micrometers (their absolute values), in place of the resolution tags
([§4.4](#44-arrays)). The summary's `ChNames` name the channels of the `omero` as the OME-XML's
`Channel` names do. The whole summary is the root's `micromanager` member ([§5](#5-source-metadata)).

### 7.6 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the file: what it found of the file's known structures,
in TIFF's own terms, for a projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). Its JSON Schema is
[tiff/description.json](description.json). It holds none of an output's decisions: which IFDs
are the levels and planes ([§4.1](#41-planes), [§4.2](#42-pyramid-levels)), the axes, sizes, data
type and codecs ([§4.3](#43-data-types-and-codecs), [§4.4](#44-arrays)), how strips are joined,
padded and sharded ([§4.5](#45-strips)), the scales and position ([§4.4](#44-arrays)), the `omero`
and the root's source metadata ([§5](#5-source-metadata)) are the projection's. Those decisions are refkv's
**plan** of the file, made from the description alone by the function the convention's projection
calls; a layout that wants another image makes its own from the description. A QPTIFF's description
is a TIFF's, with each IFD's QPI description and without the structures of the first IFD's
ImageDescription (formats/qptiff/spec.md [§7.1](../qptiff/spec.md#71-the-description)); an NDPI's is its own
(formats/ndpi/spec.md [§7.1](../ndpi/spec.md#71-the-description)). Of an image across files
([§7.4](#74-several-files)), it is the named file's, with `named_key`, the named file's key, and
`files`, each other file's `key` and `description`, every element of each the store IR's; read from a listed
store, it also has `ignored`, the keys the listing ignored ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)), in
ascending order of their UTF-8 bytes, absent when there are none.

It is a JSON object with these members:

| member | value |
|---|---|
| `byte_order` | `little` or `big`, the header's ([§2](#2-the-source)) |
| `bigtiff` | whether the file is a BigTIFF |
| `size` | the file's size in bytes |
| `ifds` | the IFDs of the tree ([§7.1](#71-reading)): the main chain's and their SubIFDs', in the order the profile read them, each an object below; the IFDs other pointer tags lead to are the IR's alone |
| `chain` | the main chain, as indexes into `ifds` |
| `ome` | the first IFD's OME-XML ([§3](#3-ome-xml)), an object below; null without one |
| `imagej` | the ImageJ hyperstack the first IFD's ImageDescription describes ([§4.1](#41-planes)), an object below; null without one |
| `micromanager` | the Micro-Manager header ([§7.5](#75-micro-manager-stacks)): `summary`, the summary, and `index_map`, its entries, each `[channel, slice, frame, position, IFD offset]`; null without one |
| `aperio` | the fields of an ImageDescription that starts `Aperio`, split at `\|` and then at the first `=`, each name and value with white space trimmed, the first of each name, in order; null without one |
| `lzw_tails` | the short last LZW strips, below |

An IFD is an object:

| member | value |
|---|---|
| `offset`, `element` | its offset, and its IR element (`ifds/<i>` or a SubIFD's, [formats/tiff/source-model.md](source-model.md#elements)) |
| `subifds` | its SubIFDs the profile read, as indexes into `ifds` |
| `tags` | each tag of the profile's table it has ([§2](#2-the-source)) but SubIFDs, and EER's 65007 to 65009 where they are unsigned, by its number: `type`, its field type; `count`, its count; and `value`, the values the profile reads, a scalar's first and an array's every value, integers as a list, rationals as `[numerator, denominator]` pairs, an ASCII ImageDescription as a text value up to its first NUL ([§12](#12-source-metadata-as-json)), and JPEGTables in base64. An ImageDescription of another field type is left out, as the profile does not read it. |
| `tiles`, `strips` | the IR's struct of its tiles and of its strips ([formats/tiff/source-model.md](source-model.md#elements)), or of the earlier IFD whose tables its own alias; null without one |
| `qpi` | of a QPTIFF only: its ImageDescription's QPI elements |

`ome` holds the OME-XML as [§3](#3-ome-xml) reads it: `uuid`, the root's `UUID`; `name`, the first
`Image`'s `Name`; `pixels`, the `Pixels` element's attributes; `tiff_data`, each `TiffData` with its
`attributes`, its `file` (its `UUID`'s `FileName`, else the `UUID`'s text) and its `uuid` (that
text); `plane`, the first `Plane` at (0, 0, 0); and `channels`, the first 64 `Channel` elements'
attributes. Attribute values have their references decoded.

`imagej` holds the description's `images`, `frames`, `channels` and `slices` (each 1 without its
line), `plane_bytes`, the bytes of a plane of a stack in one IFD (null when its planes are the main
chain's IFDs), and `planes`, of such a stack, each later plane's IR struct (`imagej/planes/<p>`,
[formats/tiff/source-model.md](source-model.md#elements)) as `element`, its `strips` struct, and its strips' `data` elements in IFD 0's
order.

A **short last LZW strip** is the last strip of a sample plane of an IFD in strips under compression
5 whose rows are fewer than RowsPerStrip, of at least a byte, within the file, and read to at most
3 × its decoded size + 64 bytes ([§4.5](#45-strips)). Such a strip whose zeros pass the budget
`tiff.max_padding` (2^22, 4194304, by default), or whose read passes the budget `tiff.max_tail_read`
(2^24, 16777216, by default) (QPTIFF's `qptiff.` ones in a QPTIFF file), refuses the input with a
budget error naming it, `the image at <offset> pads its last LZW strip with <n> zero bytes, more than
<limit>` or `the image at <offset>'s last LZW strip would be read up to <n> bytes for its tail,
more than <limit>`. Each is `ifd` (an index into `ifds`), `strip` (its index in the IFD's
strip tables), `offset`, `read` (the bytes read), and either `prefix` and `tail` or `problem`: its
stream cut where its output reaches its rows, keeping its first `prefix` bytes, and the codes in
base64 that then continue it with zero rows to RowsPerStrip rows; or why the stream does not reach
its rows.

What the projection makes from it, and the parser still decides:

- The IR's planes of an ImageJ stack in one IFD (`imagej/planes/<p>`) follow the hyperstack the
  parser found, as the elements of the source model do.
- The parser checks the source model (the header, the IFDs and their values, [§7.1](#71-reading)),
  and the files an image across files names ([§7.4](#74-several-files)), whose sizes and formats
  the plan checks. The checks of the image ([§7.2](#72-rejection)) are the plan's: an input the
  parser accepts is rejected where the convention's projection makes its plan.
- The IR holds no planes of the OME-XML: which IFD holds which plane is the plan's.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 8. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's TIFF profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in this
convention, `refkv_source` of an input read as a store, when it has source metadata
([§13](#13-the-sources-bytes)). A node that declares it has, in its attributes, the members of a
<a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the CMO of [§1](#1-declaration) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on any other node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "tiff", "version": N, "source": {"url": "<U>"}, "tiff": S}
```

and on any other node `{"tiff": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§5](#5-source-metadata) specifies: what the source's
header or metadata holds for that node, translated by [§12](#12-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"tiff"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"tiff"` | object | optional | `S`, the root's source metadata, a [`TiffRoot`](#type-tiffroot); present only when `S` has at least one member |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"tiff"` | object | required | `S`, the node's source metadata, which has at least one member |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the source: of the file for a file input, and of the named file for a file read as a store ([§7.4](#74-several-files)) |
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
| `ome` | OME-NGFF 0.5 ([§10](#10-images)) | the image, the root |
| `zarr_conventions` | [`Declaration`](#type-declaration) | nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 9. Arrays

Every array's `zarr.json` is the JSON object below, but that a level whose short last strip cannot
be padded has the zarr-extensions `rectilinear` chunk grid ([§4.5](#45-strips)), and that a level
that shards its strips is a [`ShardedArray`](../../spec/zarrify.md#type-shardedarray) of it
([§4.5](#45-strips), [zarrify §2.1](../../spec/zarrify.md#21-virtual-shards)): its chunk shape is the
shard's, and its `codecs` are `[{"name": "sharding_indexed", ...}]`, whose inner chunks have the
chunk shape and the codecs below. The object:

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
| `data_type` | string | required | a Zarr v3 data type, which [§4.3](#43-data-types-and-codecs) gives |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis (or, for a level whose short last strip cannot be padded, the `rectilinear` grid of [§4.5](#45-strips); for a level that shards its strips, the shard's shape) |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | `0` |
| `codecs` | array of object | required | the codecs below, in their order (for a level that shards its strips, one `sharding_indexed` codec whose `codecs` are those, [§4.5](#45-strips)) |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json` (the image's is an
[`ImageGroup`](#type-imagegroup), [§10](#10-images)):

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `{}`, or a [`Declaration`](#type-declaration) when the group declares the convention ([§8](#8-attributes)) |

This document names its arrays' type, [`TiffArray`](#type-tiffarray), after this one, by the
members it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape, `codecs`, `dimension_names`
and `attributes`); the members it does not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that order: `t` (time), `c`
(channel), `z`, `y`, `x` (space). `y` and `x` are always present; [§4.4](#44-arrays) says when the
others are.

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
| 4 | `{"name": "imagecodecs_packbits"}` | the bytes are TIFF PackBits streams ([§4.3](#43-data-types-and-codecs)), run-length coded, unlike the zarr-extensions' `packbits` |
| 4 | `{"name": "numcodecs.zlib", "configuration": {"level": 1}}` | the bytes are zlib streams (RFC 1950) |
| 4 | `{"name": "refkv.tiff_lzw"}` | the bytes are TIFF LZW streams (TIFF 6.0 §13: codes packed most significant bit first, with the "early change"), each read until its output reaches the chunk's bytes ([§4.3](#43-data-types-and-codecs)) |
| 4 | `{"name": "zstd", "configuration": {"level": 0, "checksum": false}}` | the bytes are Zstandard frames |
| 4 | `{"name": "imagecodecs_lzma"}` | the bytes are xz streams |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own (and its names for numcodecs' codecs), imagecodecs-zarr's, or refkv's own,
which are named `refkv.<codec>`. This table lists them, one row per codec, by name:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `crc32c` | zarr-python | zarr-python |  |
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
| `refkv.tiff_lzw` | refkv | refkv | [§4.3](#43-data-types-and-codecs) |
| `sharding_indexed` | zarr-python | zarr-python |  |
| `transpose` | zarr-python | zarr-python |  |
| `zstd` | zarr-python | zarr-python |  |

(`sharding_indexed` is the codec of a level that shards its strips, [§4.5](#45-strips), and
`bytes` and `crc32c` are its `index_codecs`.) refkv
names a codec of its own only where none of the others decodes the chunks as the convention says:
a TIFF's LZW streams can run past their tile, which `imagecodecs_lzw` does not allow
([§4.3](#43-data-types-and-codecs)). refkv's Python package provides its own codecs to zarr-python
through the `zarr.codecs` entry points, and the `images` extra installs imagecodecs-zarr.

**Delta.** `imagecodecs_delta` is an array-to-array codec, so in decoding it applies to the array
`bytes` gives, in stored order, before `transpose` reorders it. It replaces each value by the sum
of it and every value before it along axis `axis`, the other indices fixed (with `dist` 1, a
cumulative sum), in the data type's integer arithmetic: modulo 2^bits, as two's complement for
`int`. It undoes TIFF's horizontal differencing (Predictor 2, [§4.3](#43-data-types-and-codecs)),
which starts again at each row of a tile or strip, and differences each of a pixel's interleaved
samples with the same sample of the pixel before: the samples are an axis of their own, so a sum
along `x` runs over each apart. It decodes as `imagecodecs.delta_decode(chunk, axis=axis, dist=1)`
does. (zarr-python's `numcodecs.delta`, numcodecs' `Delta`, differences the chunk flattened, across
its rows and samples, so it does not undo a horizontal predictor.)

**Floatpred.** `imagecodecs_floatpred` is an array-to-bytes codec, in the place of `bytes`, so in
decoding it gives the array `transpose` then reorders. It undoes TIFF's floating-point predictor
(Predictor 3, [§4.3](#43-data-types-and-codecs)). Each row along axis `axis` holds the most
significant bytes of its values, then their next bytes and so on, whatever the byte order, each
byte stored less the byte one sample before it, modulo 256. A chunk with an axis after `axis` has
that axis's length of samples a pixel, and the step is that length. It decodes as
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
    "axes": [{"name": "t", "type": "time"}, ...],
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
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`, only where [§4.4](#44-arrays) says so (**omero**) |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | optional | present only when [§4.4](#44-arrays) gives one (**Name**) |
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's arrays, in their order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | the pyramid levels, full resolution first |

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"t"`, `"c"`, `"z"`, `"y"` or `"x"` (**Axes**, [§9](#9-arrays)) |
| `type` | string | required | `"time"` for `t`, `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | an OME-NGFF unit ([§11](#11-units)), only when [§4.4](#44-arrays) gives one (**Pixel size**) |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"`, `"1"`, ... in order |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), followed by a [`Translation`](#type-translation) only where [§4.4](#44-arrays) gives one (**Position**) |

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
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per channel, each a [`TiffOmeroChannel`](#type-tiffomerochannel) ([§4.4](#44-arrays)) |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present when the convention gives the channel a window: in this convention, always ([§4.4](#44-arrays)) |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

## 11. Units

OME-XML unit symbols map to OME-NGFF units:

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

**Translations.** Where the convention places the image in space ([§4.4](#44-arrays),
**Position**), the translation applies to every level, and is 0 for every axis it does not name. A
position given for the center of an image of level-0 size `W0 × H0` with x and y scales `sx`, `sy`
becomes the translation `x = cx − W0 × sx / 2`, `y = cy − H0 × sy / 2` (products first).

## 12. Source metadata as JSON

[§5](#5-source-metadata) lists, for each node, the source's fields and how each becomes a member of
`S`. Unless it says otherwise:

- **Names.** A field's member is named as TIFF's own specification names the field, and members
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
exactly. Where the convention reads an integer from decimal text, it reads it within the range TIFF
declares for the value, or, where TIFF declares none, within a range the convention sets and says:
an integer outside that range is no value of the format, and the convention reads it as it reads
text that is not a number. An integer of the source's binary fields is within its field's width.

These rules apply to values the convention translates from the source's bytes. Members copied from
a JSON document of the source (a Micro-Manager stack's summary, `micromanager`,
[§7.5](#75-micro-manager-stacks)) are copied as JSON values, not translated: their numbers are read
as [spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents) says. A number written as an integer (no
fraction or exponent) is copied exactly, every digit, even beyond 2^53 − 1, and written back so; any
other number is its binary64 value. Where the convention uses a number in the layout, it uses the
binary64 value.

## 13. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by TIFF's own
specification. Which entries hold them depends on the input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input),
[§1.8](../../spec/zarrify.md#18-files-read-as-stores)):

- **A file.** The entry `refkv_source/file` is a reference whose single range is `(0, 0, Z)`, the
  whole file, `Z` its size, and the root's [`Source`](#type-source) has the member `size`, `Z`.
  There is no such entry when `Z` is 0.
- **A file read as a store** ([spec/zarrify.md §1.8](../../spec/zarrify.md#18-files-read-as-stores),
  [§7.4](#74-several-files)), whose objects are then the files it found, the named one and those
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
