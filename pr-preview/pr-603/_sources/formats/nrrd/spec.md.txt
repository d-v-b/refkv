# NRRD

The Zarr layout of a NRRD input (Teem's "nearly raw raster data": a `.nrrd` file whose text
header is followed by its data, or a detached header, `.nhdr`, and the data file it names), and
the translation of its header into JSON. The rules this convention shares with refkv's other conventions
are stated in [Part 3](#part-3-the-conventions-general-rules), for it alone. How refkv produces
this layout as a reference store, which files it reads and which inputs it rejects, is the NRRD
profile, [Part 2](#part-2-the-profile) below. The format is Teem's
[Definition of NRRD File Format](https://teem.sourceforge.net/nrrd/format.html), cited here as
"the NRRD definition".

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `23e0c600-8da6-40f1-81e7-ab246e948e88` ·
Schema: [schema.json](schema.json)

Changes: [changes/nrrd/](changes/), one file per change.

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
   that is large, or that grows with the data, is on the source metadata node ([§9](#9-attributes)), which a reader only opens when it wants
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
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"nrrd"`, `version` the convention's version, `source.url` the header file's URL (the object URL of its key in the store, [spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)), for an attached or a detached header ([§1](#1-declaration)) |
| `zarr.json#/attributes/refkv_zarrified/nrrd` | attribute | [`NrrdRoot`](#type-nrrdroot) | the root's source metadata ([§5.1](#51-the-root)) |
| `0/zarr.json` | array | [`NrrdArray`](#type-nrrdarray) | the data's values ([§4.1](#41-the-array)) |
| `0/c/<coords>` | chunk | [`NrrdChunk`](#type-nrrdchunk) or [`NrrdStreamChunk`](#type-nrrdstreamchunk) | every chunk of the array ([§8.5](#85-chunks)): an `NrrdChunk` for the raw encoding, the one `NrrdStreamChunk` for the gzip or bzip2 encoding |
| `refkv_source/objects/<k>` | object | [the reference `(i, 0, s)`](#table-source) | each file read that no other entry references whole ([§15](#15-the-sources-bytes)): the header file (which holds the data for an attached header), and a detached header's data file unless its one chunk references it whole |

| placeholder | value |
|---|---|
| `<coords>` | the chunk's coordinates along the array's axes, in decimal, one key segment each: `<t>/<c>/<z>/<y>/<x>`, each only for the axes present (so it stands for two to five segments); all 0 for the gzip or bzip2 encoding's one chunk |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with the header file's URL
as `source.url` (the object URL of its key in the store,
[spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) and its source metadata of
[§5.1](#51-the-root) as the member `"nrrd"`. Its CMO is:

```json
{
  "uuid": "23e0c600-8da6-40f1-81e7-ab246e948e88",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/nrrd/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/nrrd/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a NRRD source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables) says how to read
this and the other type tables), with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"23e0c600-8da6-40f1-81e7-ab246e948e88"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/nrrd/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-nrrd-v<N>/formats/nrrd/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/nrrd/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-nrrd-v<N>/formats/nrrd/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a NRRD source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, its tags and the URLs at each, and what a reader does with a version it
does not know, are those of [spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and
versions**.

The array has no attributes.

## 2. The header

A NRRD input is one array. Its **header** is text: lines, each ended by a LF (`0A`), a CR
(`0D`) before the LF being part of the line end. A line's **text** is its bytes without its line
end; the last line of a file may end at the file's end, without a LF, its text all of it. The
first line is the **magic**, `NRRD0001` to `NRRD0005`. Each later line is, in this order of
tests (the first row that matches it applies):

| line | when its text | what it holds |
|---|---|---|
| a **comment** | starts with `#` | the comment: the text from its first byte that is neither `#` nor a space (a comment of no bytes is not kept) |
| a **key/value pair** | holds `:=` | the key, the text before the first `:=`, and the value, the text after it, each unescaped (`\n` is a LF and `\\` a backslash; any other backslash is itself). A key given twice keeps its last value, at its first place |
| a **field** | otherwise | its **identifier**, the text before the first `:`, in any case, and its **descriptor**, the text after the `:` (which a space follows, [§8.1](#81-the-header)), without the spaces and tabs that start it and the whitespace (space, tab, CR, LF, VT, FF) that ends it |

The header of an **attached** input ends with a **blank line**, a line of no text after the
magic, and the data follows it in the same file. A **detached** header (one with a `data file`
field) ends with a blank line or at its file's end, and its data is in its **data file**
([§8.3](#83-the-data-file)).

The fields are those of the NRRD definition, each named here by its name there; some have an
alternate identifier, which names the same field:

| field | alternate identifier | what it holds |
|---|---|---|
| `dimension` | | the number of axes, `n` |
| `type` | | the data type ([§3](#3-data-types-and-encodings)) |
| `block size` | `blocksize` | the bytes of a `block` |
| `encoding` | | how the data is written ([§3](#3-data-types-and-encodings)) |
| `endian` | | `little` or `big`: the data's byte order |
| `content` | | a description of the array |
| `min`, `max` | | the data's least and greatest values |
| `old min`, `old max` | `oldmin`, `oldmax` | the range quantized integer data came from |
| `data file` | `datafile` | a detached header's data file or files |
| `line skip`, `byte skip` | `lineskip`, `byteskip` | the lines, then the bytes, before the data |
| `number` | | the number of values (ignored by the NRRD definition) |
| `sample units` | `sampleunits` | the values' unit |
| `sizes` | | the axes' sizes, one per axis |
| `spacings`, `thicknesses` | | per axis, numbers |
| `axis mins`, `axis maxs` | `axismins`, `axismaxs` | per axis, numbers |
| `centers` | `centerings` | per axis, `cell`, `node`, `???` or `none` |
| `labels`, `units` | | per axis, quoted strings |
| `kinds` | | per axis, what the axis's samples are ([§4.1](#41-the-array)) |
| `space`, `space dimension` | | the space the array lies in, or its dimension `d` |
| `space units` | | per space coordinate, quoted strings |
| `space origin` | | a vector: the first sample's position |
| `space directions` | | per axis, a vector or `none` |
| `measurement frame` | | `d` vectors |

The axes are numbered from 0, the **fastest** first: the data holds the array in the order in
which axis 0 varies fastest and axis `n − 1` slowest. These conventions read the descriptors:

| value | read as |
|---|---|
| an **integer** | an optional sign and decimal digits |
| a **number** | as the NRRD definition (its section 2) reads floating-point text: one that holds `nan` (in any case) is NaN, else one that holds `-inf` is −∞, else one that holds `inf` is +∞, and any other is a decimal number (an optional sign, digits with an optional fraction, and an optional exponent), correctly rounded to binary64 |
| per-axis numbers and kinds | separated by spaces and tabs |
| **quoted strings** | `"`, any bytes (`\"` standing for a `"`), `"`, separated by spaces and tabs |
| a **vector** | `(`, numbers separated by `,` (spaces and tabs allowed around them), `)` |
| a list of vectors | vectors and `none` (in any case) separated by spaces and tabs |

## 3. Data types and encodings

The `type` field's descriptor, in lower case, gives the data type:

| `type` | Zarr data type | bytes `b` |
|---|---|---|
| `signed char`, `int8`, `int8_t` | `int8` | 1 |
| `uchar`, `unsigned char`, `uint8`, `uint8_t` | `uint8` | 1 |
| `short`, `short int`, `signed short`, `signed short int`, `int16`, `int16_t` | `int16` | 2 |
| `ushort`, `unsigned short`, `unsigned short int`, `uint16`, `uint16_t` | `uint16` | 2 |
| `int`, `signed int`, `int32`, `int32_t` | `int32` | 4 |
| `uint`, `unsigned int`, `uint32`, `uint32_t` | `uint32` | 4 |
| `longlong`, `long long`, `long long int`, `signed long long`, `signed long long int`, `int64`, `int64_t` | `int64` | 8 |
| `ulonglong`, `unsigned long long`, `unsigned long long int`, `uint64`, `uint64_t` | `uint64` | 8 |
| `float` | `float32` | 4 |
| `double` | `float64` | 8 |

The layout has three **encodings**, from the `encoding` field's descriptor in lower case (`B = b
× s_0 × … × s_{n−1}`, `s_i` the sizes):

| `encoding` | encoding | the data |
|---|---|---|
| `raw` | raw | the array's `B` bytes as they are in memory, in the byte order of the `endian` field |
| `gzip`, `gz` | gzip | those bytes compressed into a gzip stream (RFC 1952), which runs to the end of its file |
| `bzip2`, `bz2` | bzip2 | those bytes compressed into a bzip2 stream, which runs to the end of its file |

The profile rejects the others ([§8.2](#82-the-fields)).

## 4. The image

The hierarchy is one image at the root ([§11](#11-images)), without
a name, with one array at path `"0"`: the root `zarr.json` is `{"zarr_format": 3, "node_type":
"group", "attributes": A}` (an [`ImageGroup`](#type-imagegroup)), where `A`
has `ome` (`M`, below, an [`OmeImage`](#type-omeimage)), `zarr_conventions`
and `refkv_zarrified` ([§1](#1-declaration)).

### 4.1 The array

**Axes.** Each header axis `i` has a **role**, by its kind when the header has `kinds` and the
kind is neither `???` nor `none`, and otherwise by `space directions` (the first row that
matches it applies):

| axis `i` | role |
|---|---|
| its kind is `domain` or `space` | **space** |
| its kind is `time` | **time** |
| its kind is any other (`list`, `vector`, `RGB-color`, `3D-symmetric-matrix`, ..., `stub`, `scalar`) | **channel** |
| it has no kind (no `kinds`, or `???` or `none`), and the header has `space directions` and axis `i`'s is `none` | **channel** |
| it has no kind, otherwise | **space** |

The convention accepts 2 or 3 axes of the role space, at most one of time and at most one of
channel: it rejects any other header, whose IR and description the parser gives
([§8.2](#82-the-fields)). The axes of the role space are, in the header's order, `x`,
`y` and `z`; the axis of the role time is `t` and that of the role channel `c`. The array's
axes are `t`, `c`, `z`, `y`, `x`, each only when present, in that order ([§11](#11-images)), and
the root's source metadata records each header axis's image axis ([§5.1](#51-the-root)).

**Stored order.** The data is a row-major array `V` whose axes are the header's, slowest first
(axis `n − 1` outermost, axis 0 innermost), each of its size; its elements are `b` bytes. Its
axes are the array's, in another order when the header's axes are not in the order `x`, `y`,
`z`, `c`, `t` (a color axis stored fastest, a time axis inside the volumes).

<a id="type-nrrdarray"></a>**`NrrdArray`**, the array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | each axis's size, in the array's order |
| `data_type` | string | required | from [§3](#3-data-types-and-encodings) |
| `chunk_grid` | object | required | regular. **Chunk shape:** for the raw encoding, `V` is cut as [§14](#14-source-values-as-arrays) cuts contiguous values, with the chunk limit `L = 131072` (2^17) bytes, as the NIfTI convention cuts its voxels; the array's chunk shape is that chunk shape, each axis's size in the array's axis order. For the gzip and bzip2 encodings, it is the array's shape: one chunk ([§4.2](#42-compressed-encodings)) |
| `codecs` | array of object | required | the codecs below ([§10](#10-arrays)), in their order: `transpose` when its row says, always one `bytes` codec, then `refkv.skip`, and `gzip` or `numcodecs.bz2`, when their rows say |
| `dimension_names` | array of string | required | the axes: `t`, `c`, `z`, `y`, `x`, each only when present (**Axes**, above) |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

Its codecs, in this order:

| codec | when |
|---|---|
| `{"name": "transpose", "configuration": {"order": [...]}}` | the axes of `V` are in another order than the array's: `order` is the index in the array's axes of each axis of `V`, in the order of `V` (`[1, 2, 0]` for an image whose axis 0 is a color axis, `c`, `y`, `x`) |
| `{"name": "bytes", "configuration": {"endian": E}}` | the data type is larger than 1 byte: `E` is the `endian` field's (`"little"` or `"big"`) |
| `{"name": "bytes"}` | the data type is 1 byte |
| `{"name": "refkv.skip", "configuration": {"length": k}}` | the gzip or bzip2 encoding with a `byte skip` `k` above 0: the NRRD definition skips those bytes in the decompressed data |
| `{"name": "gzip", "configuration": {"level": 1}}` | the gzip encoding: its level, which decoding ignores, is written as the `numcodecs.zlib` codec's is |
| `{"name": "numcodecs.bz2", "configuration": {"level": 1}}` | the bzip2 encoding: its level, which decoding ignores, is written as the gzip codec's is |

**Chunks:** every chunk is present. The chunk with coords `q_a` along each axis `a` is the
chunk of `V` with the same coords along the same axes: for the raw encoding, the bytes that
[§14](#14-source-values-as-arrays) gives it, in the order of `V`,
which the transpose codec puts in the array's order, an edge chunk along the cut axis followed
by zero bytes up to the whole chunk ([`NrrdChunk`](#type-nrrdchunk)); for the gzip or bzip2
encoding, the compressed stream ([`NrrdStreamChunk`](#type-nrrdstreamchunk)).

The array holds the data's values; nothing the header says about them (`min`, `max`, `old min`,
`old max`, `sample units`) is applied. They are in the source metadata ([§5](#5-source-metadata)).

### 4.2 Compressed encodings

A gzip-encoded NRRD's data is one deflate stream of the whole array, as the `gzip` program
writes it. A deflate stream has no index: its blocks start at bit offsets that only decoding
finds, and each block may refer to the 32 KiB of output before it, so no part of the stream can
be decoded without decoding the stream up to it. The layout could therefore only cut the array
into chunks at block boundaries by decompressing the data (which a zarrifier must not read,
[spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), "Structure only"), and then would need a codec
that starts mid-stream from a given window. It takes the one form that keeps the stream as it
is: **one chunk of the whole array**, a reference to the stream, which Zarr's `gzip` codec
decodes.

The cost is reads: nothing is copied and every value is exact, but the chunk is coarse. A reader
decompresses the whole stream to read any value, holds the whole array in memory to do so, and
reads it with no concurrency. This suits the inputs gzip NRRDs usually are (volumes of a few
hundred megabytes at most, such as the IMPC's embryo scans); a reader that needs random access
to a large volume should decompress it once and store it chunked. The profile does not decompress
the stream, so a stream that does not decode to exactly `B` bytes (a damaged file, or one with
other bytes after its gzip members, or whose `byte skip` is wrong) is not detected: reading its
chunk fails.

A bzip2-encoded NRRD's data takes the same form, for a like reason: bzip2's blocks decode
independently, but they start at bit offsets that only a scan of the compressed data finds, so
the layout could only cut the array at block boundaries by reading the data. Its one chunk is a
reference to the stream, which zarr-python's `numcodecs.bz2` codec decodes (every stream, where
the file holds several one after another), at the same cost in reads.

### 4.3 Scales, units and position

A number is **valid** if it is finite and positive. The NRRD definition places an image in a
**space** by `space directions` (a vector per axis: the step in space from one sample to the next
along it) and `space origin` (the first sample's position), and otherwise by `spacings`.
OME-NGFF 0.5 places an image only by a scale and a translation per axis, so the orientation is
**applied** only when it is **axis-aligned**: when the header has `space directions`, every axis
of the role space has a vector, and the vector of the axis `x`, `y` or `z` (the `j`-th, from 0)
has a component `j` (the space has more than `j` coordinates), which is valid, and every other
component 0. (A space of more coordinates than spatial
axes, such as a 2-D image in a 3-D space, or a space with a time coordinate, is axis-aligned when
those components are 0.)

**Scales.**

| axis | scale |
|---|---|
| `x`, `y`, `z` | with an applied orientation, component `j` of the axis's vector. Otherwise, for an axis that has a vector, the vector's length, `sqrt(v_0² + … + v_{d−1}²)` (squares summed in order, each operation in binary64, [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic)), when every component is finite and the length is valid; and for an axis without one, its `spacings` value when the header has `spacings` and the value is valid. Otherwise 1 |
| `t` | its `spacings` value when valid, else 1 |
| `c` | 1 |

So an oblique or flipped orientation, such as the common left-posterior-superior one whose `x`
step is negative, places the image by the directions' lengths alone: it is not rotated or
flipped, and has no translation. The directions themselves are always in the source metadata.

**Units.** An axis whose scale is not 1 for a lack of a valid value has a unit when:

| axis | it has a unit when |
|---|---|
| with an applied orientation, axis `x`, `y` or `z` (the `j`-th) | `space units` value `j` is a length symbol of [§12](#12-units) (`mm`, `um`, `µm`, `nm`, ...) |
| with an orientation that is not applied, an axis with a vector | every `space units` value is the same length symbol |
| an axis without a vector, or `t` | its `units` value is a length symbol (`x`, `y`, `z`) or a time symbol (`s`, `ms`, `min`, `h`; `t`) |

The unit is the symbol's, as [§12](#12-units) maps it; any other symbol gives no unit.

**Translation.** With an applied orientation and a `space origin` whose components are all
finite, the image has a translation ([§12](#12-units)): component `j`
of the origin for the axis `x`, `y` or `z` (the `j`-th), and 0 for `t` and `c`. Otherwise it has
none.

### 4.4 Channels

`M` has an `"omero"` member, an [`Omero`](#type-omero), `{"channels":
[...]}`, in these two cases, and in no other. Its `channels` are
[`OmeroChannel`](#type-omerochannel)s, each `{"label": l, "color": k,
"active": true, "window": W}`, `W` a [`Window`](#type-window):

| case | when | channels | `label` and `color`, `(l, k)` | `window` |
|---|---|---|---|---|
| **color** | the image has a `c` axis whose kind is `RGB-color` of size 3 or `RGBA-color` of size 4, and its data type is `uint8` | one per sample | `("R", "FF0000")`, `("G", "00FF00")`, `("B", "0000FF")` and, for `RGBA-color`, `("A", "FFFFFF")` | `{"min": 0, "max": 255, "start": 0, "end": 255}` |
| **display range** | otherwise, when the `min` and `max` fields are numbers ([§2](#2-the-header)) that are finite and `max > min`, and the image's `c` axis has at most 64 samples (1 when it has none) | one per index `k` along `c` | `("C<k>", "FFFFFF")`, `k` in decimal | `{"min": lo, "max": hi, "start": lo, "end": hi}`, `lo` and `hi` the two numbers |

## 5. Source metadata

The root's source metadata `S` ([§9](#9-attributes)) is an object
with the members of [§5.1](#51-the-root), in that order, translated by
[§13](#13-source-metadata-as-json). Everything else the files hold is in
their bytes, which the hierarchy references under `refkv_source/objects/`
([§15](#15-the-sources-bytes)).

### 5.1 The root

<a id="type-nrrdroot"></a>**`NrrdRoot`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `magic` | string | required | the magic, `"NRRD0001"` to `"NRRD0005"` |
| `fields` | object of [`Text`](#type-text) | required | one member per field of the header, in the header's order, named by the field's name of [§2](#2-the-header) (a field given by its alternate identifier is named as its field: `datafile` is `"data file"`), whose value is its descriptor as a text value. Every field is here, those the layout does not read included (`content`, `labels`, `centers`, `thicknesses`, `measurement frame`, ...), and as written: `"space directions": "(0.5,0,0) (0,0.75,0) (0,0,1.25)"`. Its names are those of the first column of [§2](#2-the-header)'s table, and `dimension`, `type`, `encoding` and `sizes`, which the profile requires ([§8.2](#82-the-fields)), are always among them |
| `key_values` | object of [`Text`](#type-text) | required | one member per key/value pair, named by its key (unescaped, a [`Name`](#type-name), as [§13](#13-source-metadata-as-json) reads one), whose value is the pair's last value, unescaped, as a text value. Spaces around `:=` belong to the key and the value, as the NRRD definition says |
| `comments` | array of [`Text`](#type-text) | required | the comments, in order, as text values |
| `data_type` | string | required | the Zarr data type ([§3](#3-data-types-and-encodings)) |
| `encoding` | string | required | `"raw"`, `"gzip"` or `"bzip2"` |
| `byte_order` | string | optional | `"little"` or `"big"`, present when the header has an `endian` field |
| `axes` | array of string | required | each header axis's image axis (`"x"`, `"y"`, `"z"`, `"t"` or `"c"`), in the header's order, the fastest first |
| `data_file` | string | optional | a detached header's data file, its key ([§8.3](#83-the-data-file)); present for a detached header only |
| `orientation` | [`NrrdOrientation`](#type-nrrdorientation) | optional | present when the header has `space directions` |

<a id="type-nrrdorientation"></a>**`NrrdOrientation`**:

| member | type | presence | value |
|---|---|---|---|
| `applied` | boolean | required | `A`, whether the orientation is applied ([§4.3](#43-scales-units-and-position)) |

`fields`, `key_values` and `comments` hold the whole header but its line ends, so that a reader
who needs, say, a diffusion scan's gradients (key/value pairs such as `DWMRI_gradient_0001`), its
measurement frame, or the full orientation of an oblique volume finds it here, as the header
wrote it. The other members are derived from them, so that a reader need not repeat the rules of
[§3](#3-data-types-and-encodings) and [§4](#4-the-image).

## 6. Example

The fixture `formats/nrrd/fixtures/nrrd_space_lps_aligned.nrrd`, served at
`https://example.org/brain/nrrd_space_lps_aligned.nrrd`, is this header and 240 bytes of
little-endian `int16` data after it:

```
NRRD0004
type: short
dimension: 3
sizes: 6 5 4
endian: little
encoding: raw
space: left-posterior-superior
space directions: (0.5,0,0) (0,0.75,0) (0,0,1.25)
space origin: (-12,3.5,40)
space units: "mm" "mm" "mm"
kinds: domain domain domain

```

Its axes are `x`, `y` and `z`, in that order, and its orientation is axis-aligned, so its root
`zarr.json` has these attributes (the CMO elided):

```json
{
  "ome": {
    "version": "0.5",
    "multiscales": [{
      "axes": [{"name": "z", "type": "space", "unit": "millimeter"},
               {"name": "y", "type": "space", "unit": "millimeter"},
               {"name": "x", "type": "space", "unit": "millimeter"}],
      "datasets": [{"path": "0", "coordinateTransformations": [
        {"type": "scale", "scale": [1.25, 0.75, 0.5]},
        {"type": "translation", "translation": [40.0, 3.5, -12.0]}]}]
    }]
  },
  "zarr_conventions": [C],
  "refkv_zarrified": {
    "profile": "nrrd",
    "version": 0,
    "source": {"url": "https://example.org/brain/nrrd_space_lps_aligned.nrrd"},
    "nrrd": {
      "magic": "NRRD0004",
      "fields": {
        "type": "short", "dimension": "3", "sizes": "6 5 4", "endian": "little", "encoding": "raw",
        "space": "left-posterior-superior", "space directions": "(0.5,0,0) (0,0.75,0) (0,0,1.25)",
        "space origin": "(-12,3.5,40)", "space units": "\"mm\" \"mm\" \"mm\"", "kinds": "domain domain domain"
      },
      "key_values": {},
      "comments": [],
      "data_type": "int16",
      "encoding": "raw",
      "byte_order": "little",
      "axes": ["x", "y", "z"],
      "orientation": {"applied": true}
    }
  }
}
```

Its array has the shape and chunk shape `[4, 5, 6]`, the codecs `[{"name": "bytes",
"configuration": {"endian": "little"}}]`, and its one chunk `0/c/0/0/0` is the range `(241, 240)`
of the file, the data after the header's 241 bytes.

The detached header `formats/nrrd/fixtures/nrrd_detached_gzip.nhdr` names the data file
`./nrrd_detached_gzip_files/data.raw.gz`, whose first line its `line skip: 1` passes over: the
array's one chunk is the range `(8, 140)` of the object `nrrd_detached_gzip_files/data.raw.gz`,
the gzip stream to the file's end, its codecs `bytes` and `gzip`; the archive's url sources are
that file's URL and the header's, which `refkv_source/objects/nrrd_detached_gzip.nhdr` references
whole, and the root's `source.url` is the header's.

## 7. What the layout does not express

- **Several data files.** A detached header whose `data file` field is a list (`LIST`) or a
  pattern (`slice%03d.raw 1 60 1`) splits the array across files, one slab per file, each with its
  own line and byte skips. Each could be a run of chunks of its own file, but a compressed slab is a
  chunk only when the slabs cut the array along chunk boundaries, and the profile's store run
  would probe a file per slab; the profile reads one data file.
- **Text and hex data**, which no chunk can reference as binary values.
- **Block data** (`type: block`), opaque records of no data type.
- **Axes OME-NGFF cannot place**: one spatial axis or more than three, two time axes, or two
  channel axes (a list axis beside a color axis, a matrix stored as two axes). Such inputs are
  rejected rather than given a layout of their own.
- **Oblique orientations**, which are recorded but not applied ([§4.3](#43-scales-units-and-position)).

# Part 2. The profile

The NRRD profile of [spec/zarrify.md](../../spec/zarrify.md) is [§8](#8-nrrd-profile) of this document.
What every profile's Part 2 shares is in [spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).
The input is the header file and, for a detached header, its data file, and the profile also
says which of them are read.

## 8. NRRD profile

The input is a **file input** that names the header file (a URL, or a local path), which its
**signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/nrrd/profile.json](../../formats/nrrd/profile.json)) chose: bytes 0–6 of `H` are `NRRD000` (`4E 52 52 44
30 30 30`), byte 7 is a digit from `1` to `5`, and byte 8 is a LF or a CR. (The magic of 1998's
files, `NRRD00.01`, does not match.) The profile reads the input as a **file read as a store**
([spec/zarrify.md §1.8](../../spec/zarrify.md#18-files-read-as-stores)): the store URL is the header
file's directory, its objects are the header file, at its key, and a detached header's data
file, which the profile probes for ([§8.3](#83-the-data-file)), and the root's `source.url` is
the header file's object URL.

### 8.1 The header

The header file is read from its start: its first `min(size, 65536)` bytes, then, while the
bytes read hold no blank line after the magic and do not reach the file's end, as many bytes
again as are held (each read doubling them), up to 2^24 bytes in all, the budget
`nrrd.max_header`, which a caller raises ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)).
A detached header's file, which `refkv_source/objects/<k>` references whole, is read whole: by its
first read when it is at most 65536 bytes, by the reads of its header when they reach its end, else
in one request in the parser's last batch. The header
([§2](#2-the-header)) is the bytes through the blank line that ends it, or, when none does, the
whole file. The input is rejected when:

- its first line is not `NRRD0001` to `NRRD0005` (the file's first line is checked as soon as it
  is read, or its first 8 bytes when the line is longer): `not a NRRD header: its first line is
  not NRRD0001 to NRRD0005`;
- the header is longer than 2^24 bytes, `nrrd.max_header`: 2^24 bytes do not hold a blank line
  and the file is longer, or the header the reads held ends past them, `budget: no blank line ends
  the NRRD header within its first 16777216 bytes (limit "nrrd.max_header")`, the limit's value in
  place of 16777216;
- a line is none of a comment, a key/value pair and a field; a key/value pair's key is empty; a
  field's identifier is not followed by a space or the line's end, is not a field's of
  [§2](#2-the-header) in any case, or names a field the header has given already: `line <n> of
  the header: ...`, `<n>` the line's number, the magic's 1;
- the header has no `data file` field and no blank line ends it: `the header ends at the end of
  the file, without the blank line before the data`.

The lines after a `data file` field whose descriptor's first word is `LIST` are the names of the
data files (the NRRD definition's third form, which ends the header), not fields: they are not
read as lines of the header, and [§8.3](#83-the-data-file) rejects the input.

### 8.2 The fields

The fields are checked in this order, each only by what the layout reads of it; the descriptor
is read without the spaces and tabs around it where one value is read. A field the header lacks
is not checked, unless it is required.

- `dimension` is required, an integer from 1 to 16: `n`.
- `type` is required, in the table of [§3](#3-data-types-and-encodings) (in lower case); `block`
  is rejected: `the NRRD type block is not supported: its blocks are opaque, of no data type`.
- `encoding` is required, `raw`, `gz`, `gzip`, `bz2` or `bzip2` (in lower case). `ascii`, `text`,
  `txt` and `hex` are rejected (their values or bytes are text, which no chunk can reference as
  binary): `the NRRD encoding <e> is not supported: <why>`.
- `endian`, when present, is `little` or `big` (in lower case); it is required when the data
  type is larger than 1 byte.
- `sizes` is required: `n` integers from 1 to 2^53 − 1.
- `line skip` is an integer from 0 to 2^53 − 1, and `byte skip` from −1 to 2^53 − 1. With the
  gzip or bzip2 encoding, `byte skip` MUST NOT be −1: it counts back from the data's end, which
  only decompressing can find.
- `data file`: [§8.3](#83-the-data-file).
- `space` and `space dimension` are not both present. `space` is one of the NRRD definition's
  spaces (in lower case: `right-anterior-superior` or `RAS`, ..., `3D-left-handed-time`), whose
  dimension is `d`; `space dimension` is an integer from 1 to 16, `d`. `space directions`, `space
  origin`, `space units` and `measurement frame` are present only with one of them.
- `space directions`: `n` vectors and `none`, each vector of `d` numbers. `space origin`: one
  vector of `d` numbers. `space units`: `d` quoted strings.
- `spacings`: `n` numbers. `units`: `n` quoted strings. `kinds`: `n` kinds of the NRRD
  definition (in lower case: `domain`, `space`, `time`, `list`, ..., `???`, `none`).

A value that is not as these require is rejected: `the <field> field "<descriptor>" ...`. The
axes' roles ([§4.1](#41-the-array)) are not the parser's to check: refkv's convention rejects a
header without 2 or 3 axes of the role space, at most one of time and at most one of channel, for
an output of refkv's, as `the image needs 2 or 3 spatial axes, ...`, `the image has at most one
time axis, ...` or `the image has at most one channel axis, ...`. `min`
and `max` are read as numbers when they are ([§4.4](#44-channels)) and are never rejected; no
other field is checked: `content`, `block size`, `old min`, `old max`, `number`, `sample units`,
`thicknesses`, `axis mins`, `axis maxs`, `centers`, `labels` and `measurement frame`'s vectors
are recorded as written ([§5.1](#51-the-root)).

### 8.3 The data file

A detached header's `data file` descriptor names its one data file: a path relative to the header file's directory. Its **key** is the descriptor's
segments (the parts between `/`) without the segments `.`, joined by `/`. The input is rejected
when:

- the descriptor's words (separated by spaces and tabs) are `LIST` and any others, or are 4 or 5
  words of which the first holds `%` and the others are integers: `the data file field
  "<descriptor>" names several data files, which the profile does not read`;
- the descriptor is not UTF-8, starts with `/`, has no segment but `.`, or has an empty segment,
  a segment `..`, or a segment that holds `\`, `:` (a Windows path, a drive, a URL's scheme, which
  could name a file outside the directory) or a NUL byte (which no local file's name can hold):
  `the data file "<descriptor>" is not a path below the header's directory`;
- the key is the header file's: `the data file "<descriptor>" is the header's own file`.

The data file is then **probed**, as the VSI profile probes a tile file
([vsi.md §9.2](../vsi/spec.md#92-the-tile-files)): the host says whether the object at its key exists,
and its size (a local file that is there, or an HTTP object whose response to the first request
is not a 404; a 404 is absent, any other failure a failure, not a rejection). An absent data file
rejects the input: `the data file "<key>" does not exist`.

### 8.4 The data

The data's **file** is the header file for an attached header and the data file for a detached
one; its **start** is the header's end for an attached header, and 0 for a detached one.

**Line skip.** When `line skip` is `L > 0` and `byte skip` is not −1, the file is read in windows
of 65536 bytes from the start, and the start moves past the `L`-th LF. The input is rejected when
the file ends first (`line skip <L> passes the end of <file>`), or when 2^24 bytes are read first,
the budget `nrrd.max_skip`, which a caller raises ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits))
(`budget: line skip <L>: its lines are more than 16777216 bytes of <file> (limit "nrrd.max_skip")`,
the limit's value in place of 16777216).

**Byte skip.** The data starts at `D`: the start plus `byte skip`, or, for `byte skip` −1, at
`size − B` of its file, `B` the raw data's bytes ([§3](#3-data-types-and-encodings)), so that the
data ends at the file's end. For the gzip and bzip2 encodings, `D` is the start: `byte skip`
counts bytes of the decompressed data, which the `refkv.skip` codec passes over ([§4.1](#41-the-array)). The input is rejected unless all of these hold:

- `B` is at most 2^53 − 1;
- for the raw encoding, `D + B` is at most the file's size;
- `D` is at least the start (the data does not begin inside the header or the skipped lines);
- for the gzip encoding, the stream, the `size − D` bytes from `D` to the file's end, is at
  least 18 bytes (a gzip member's header and trailer), and its first three bytes are `1F 8B 08`
  (a gzip member of deflate data);
- for the bzip2 encoding, the stream is at least 10 bytes, and they are `BZh`, a digit from `1`
  to `9` (the block size) and `31 41 59 26 53 59` (a block's magic number: the array holds at
  least one value, so the stream has a first block). Data whose first bzip2 stream is empty, with
  the values in a stream after it, is rejected too, though `bunzip2` would decode it.

The stream is not otherwise read: the output does not depend on the pixel data
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)).

Bytes of the file after the data are not read, as the NRRD definition says.

### 8.5 Chunks

Every chunk of the convention's array ([§4.1](#41-the-array)) is present, at `0/c/<coords>`,
and references the data's file; the output copies no data, but an edge chunk below.

- **Raw:** the chunk is referenced as [the convention §14](#14-source-values-as-arrays)
  references a chunk of contiguous values of `V` at `D` (with the chunk limit 2^17 bytes): one
  range of the data's file, followed for an edge chunk by its zero padding. Where
  [the convention §14](#14-source-values-as-arrays) makes that padding a literal
  range, it is instead the range `(z, 0, p)` of the output's **zero data source**
  ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), `z` its index (below), `p` the padding's bytes: the source holds as
  many zero bytes as the most padding any reference of the output holds. Where that section
  copies the chunk (when its reference, with the padding as a literal range, would not fit in a
  payload), the chunk is copied, with its padding (its bytes are read in the run's last batch).
- **Gzip and bzip2:** the one chunk, `0/c/0/.../0`, is one range of the data's file: `(D, size − D)`.

<a id="type-nrrdchunk"></a>**`NrrdChunk`**, a chunk of the raw encoding: the chunk of `V`
that starts `o` bytes into the data and holds `l` of its bytes, padded with `p` zero bytes
(by [the convention §14](#14-source-values-as-arrays), for the chunk at
`(i_0, …, i_{a−1}, q, 0, …, 0)`, `o` is the offset it gives the chunk's bytes, `l = m × s_a`
and `p = (c − m) × s_a`, which is 0 but for an edge chunk along the cut axis):

| part | range | presence | value |
|---|---|---|---|
| the values | source range `(0, D + o, l)` | required | the chunk's bytes in the data's file |
| the padding | source range `(z, 0, p)` | optional | when `p > 0`: the first `p` bytes of the zero data source |

Where [the convention §14](#14-source-values-as-arrays) copies the chunk, it is
instead `bytes`: the `l` bytes and the `p` zero bytes.

<a id="type-nrrdstreamchunk"></a>**`NrrdStreamChunk`**, the gzip or bzip2 encoding's one chunk,
`0/c/0/.../0`:

| part | range | presence | value |
|---|---|---|---|
| the stream | source range `(0, D, size − D)` | required | the compressed stream, from `D` to the end of the data's file (`size` its size), which the `gzip` or `numcodecs.bz2` codec decodes ([§4.2](#42-compressed-encodings)) |

The source table is one url source per file some reference uses, its size pinned
([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)): the data's file, which is the header
file for an attached header, and a detached header's file, which `refkv_source/objects/<k>`
references whole ([the convention §15](#15-the-sources-bytes)). The url sources are
followed by the zero data source, source `z`, when a reference is padded; the output has no other
data source:

| source | what | when |
|---|---|---|
| 0 | a url source: the data's file's object URL, its size pinned: the header file for an attached header, the data file for a detached one | always |
| 1 | a url source: a detached header's file's object URL, its size pinned | for a detached header |
| `z` | the zero data source ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): as many zero bytes as the most padding any reference holds; `z` is 1 for an attached header, 2 for a detached one | when a reference is padded (the raw encoding only) |

The archive has no other entries than the root's and the array's `zarr.json`, the array's chunks,
and the references to the source's bytes.

### 8.6 Summary

This section is informative. Both implementations print a one-line JSON summary, with these
members:

| member | value |
|---|---|
| `sizes` | each axis's size, by the axis's name |
| `dataType` | the array's data type |
| `encoding` | `"raw"`, `"gzip"` or `"bzip2"` |
| `detached` | whether the data is in a data file |
| `dataFile` | the data's file's key |
| `chunkShape` | the array's chunk shape |
| `chunks` | the number of the array's chunks |
| `orientation` | whether it is applied, or `null` without space directions |
| `translation` | whether the image has one |
| `batches` | the read batches, the probe included |
| `elements` | the IR's elements |
| `objects` | the IR's objects |
| `listingRequests` | the files opened beyond the header file |
| the run's counts | the other members the run gives (`reads`, ...) |

### 8.7 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the input: what it found of the header and its data, in
NRRD's own terms, for a projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). Its JSON Schema is
[nrrd/description.json](description.json). It holds none of an output's decisions: the Zarr
data type of a type ([§3](#3-data-types-and-encodings)), the axes' roles and the image's axes
([§4.1](#41-the-array)), the scales, units, position and orientation ([§4.3](#43-scales-units-and-position)),
the channels ([§4.4](#44-channels)), the chunks ([§8.5](#85-chunks)) and the root's source metadata
([§5](#5-source-metadata)) are the projection's.

It is a JSON object with these members:

| member | value |
|---|---|
| `magic`, `fields`, `key_values`, `comments` | as [`NrrdRoot`](#type-nrrdroot) gives them |
| `dimension`, `sizes`, `line_skip`, `byte_skip` | the fields' values as [§8.2](#82-the-fields) reads them: `n`, the sizes, and the skips (0 for a field the header lacks) |
| `type` | the `type` field's descriptor, trimmed, in lower case: a name of [§3](#3-data-types-and-encodings)'s table |
| `item` | the bytes of a value of the type |
| `encoding` | `raw`, `gzip` or `bzip2` (`gz` is `gzip`, `bz2` is `bzip2`) |
| `endian` | `little` or `big`, or null without an `endian` field |
| `directions` | `space directions`' vectors, each an array of numbers or null for `none`; null without the field |
| `origin`, `spacings` | `space origin`'s vector and `spacings`' numbers; null without the field |
| `space_units`, `units` | `space units`' and `units`' strings, as text values; null without the field |
| `kinds` | `kinds`' names, in lower case; null without the field |
| `min`, `max` | `min` and `max` as numbers, null when they are none or not finite |
| `header_key`, `header_size` | the header file's key and size |
| `data_key` | the data's file's key: the header file's, or a detached header's data file's ([§8.3](#83-the-data-file)) |
| `data` | the data's range in that file, `offset` and `bytes` ([§8.4](#84-the-data)) |
| `elements` | the ids of its IR elements ([NRRD's source model](source-model.md#elements)) by name: `header_file` and `data_file`, the two objects (the same for an attached header); `lines`, the header's lines in order; and `data` |
| `ignored` | read from a listed store, the keys the listing ignored ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)), in ascending order of their UTF-8 bytes; absent when there are none |

A number of `directions`, `origin` or `spacings` that is not finite is null. The array's stored
description is keyed by `header_file` ([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)).
The projection makes every decision of [§3](#3-data-types-and-encodings), [§4](#4-the-image),
[§5](#5-source-metadata) and [§8.5](#85-chunks) from the description. The store run also reads the
edge chunks the projection copies ([§8.4](#84-the-data)), once the parser is done, and gives them to
the projection apart from the description, with its count of `batches`, which the summary holds
([§8.6](#86-summary)).

The parser still makes one decision of the output: the `data` element's form names the Zarr data
type of [§3](#3-data-types-and-encodings) ([NRRD's source model](source-model.md#elements)). The projection checks the axes' roles
([§8.2](#82-the-fields)) and names the axes from them.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 9. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares this
convention, in an output refkv's profiles write. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below); in
this convention no other node has any, so the root alone declares it. It has, in its attributes,
the members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) | required | the property (below) |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "nrrd", "version": N, "source": {"url": "<U>"}, "nrrd": S}
```

`N` is the convention's version, and `S` is the root's **source metadata**, an object whose
content [§5](#5-source-metadata) specifies: what the header holds, translated by
[§13](#13-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"nrrd"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"nrrd"` | [`NrrdRoot`](#type-nrrdroot) | required | `S`, the root's source metadata, which always has at least one member |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the header file's object URL, its key in the store ([§1](#1-declaration), [spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) |

It has no `size`: the input is a file read as a store ([§15](#15-the-sources-bytes)).

There are no other members. The property holds no time and nothing about the program that
made the hierarchy, so that two conforming producers make equivalent
hierarchies from the same source. A separate convention records the program, on the root
only: [spec/provenance.md](../../spec/provenance.md), whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else (as [§11](#11-images) says of the image's,
beside its `ome`);
the layout of [§1](#1-declaration), [§4](#4-the-image) and [§11](#11-images) is what a producer of
the convention writes. A reader ignores the members it
does not know, and the convention's JSON Schema accepts them without checking them.

**The source metadata node.** The convention has no metadata that grows with the data, and keeps
no source value as an array, so the group `refkv_source`, the source metadata node, would hold
only the store's `empty` and `ignored` keys ([§15](#15-the-sources-bytes)), which it never has:
it has no `zarr.json`. The references to the source's bytes are under it, as keys that are not
nodes ([§15](#15-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§11](#11-images)) | the image, the root |
| `zarr_conventions` | [`Declaration`](#type-declaration) | the root |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 10. Arrays

The array's `zarr.json` is an [`NrrdArray`](#type-nrrdarray) ([§4.1](#41-the-array)), an
`ArrayDocument`:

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
does not contain has no entry (it reads as the fill value): every chunk of this convention's array
is present.

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, which the convention gives ([§3](#3-data-types-and-encodings)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | `0` |
| `codecs` | array of object | required | the codecs [§4.1](#41-the-array) gives, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` |

`NrrdArray` names the members it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape,
`codecs`, `dimension_names` and `attributes`); the members it does not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that order: `t` (time), `c`
(channel), `z`, `y`, `x` (space). `y` and `x` are always present; [§4.1](#41-the-array) says when
the others are.

**Codec names.** Every codec the convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own (and its names for numcodecs' codecs), or refkv's own, which are named
`refkv.<codec>`. This table lists them,
one row per codec, by name:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `gzip` | zarr-python | zarr-python |  |
| `numcodecs.bz2` | zarr-python | zarr-python |  |
| `refkv.skip` | refkv | refkv | [npy §4.4](../npy/spec.md#44-the-refkvskip-codec) |
| `transpose` | zarr-python | zarr-python |  |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says: no codec of the others drops the bytes a `byte skip` passes over in the decompressed data.
refkv's Python package provides its own codecs to zarr-python through the `zarr.codecs` entry
points.

## 11. Images

An image is a group whose `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M}}`, where `M` is the OME-NGFF
0.5 object below. The image's other attributes are those of [§9](#9-attributes) (the
convention's declaration and property), and no other member is allowed. This convention's one
image is the root ([§4](#4-the-image)). `M` is:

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

<a id="type-imagegroup"></a>**`ImageGroup`**, an image's `zarr.json`:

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
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`, only where [§4.4](#44-channels) says so |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | optional | absent: the convention gives none ([§4](#4-the-image)) |
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's arrays, in their order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | the pyramid levels, full resolution first: the one level `"0"` |

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"t"`, `"c"`, `"z"`, `"y"` or `"x"` (**Axes**, [§10](#10-arrays)) |
| `type` | string | required | `"time"` for `t`, `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | an OME-NGFF unit ([§12](#12-units)), only when [§4.3](#43-scales-units-and-position) gives one |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"` |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), followed by a [`Translation`](#type-translation) only where [§4.3](#43-scales-units-and-position) gives one |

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
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per channel, as [§4.4](#44-channels) gives them |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present when the convention gives the channel a window: [§4.4](#44-channels) gives every channel one |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

## 12. Units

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

The symbols down to `ft` are the **length symbols**, and `s`, `ms`, `min` and `h` the **time
symbols** ([§4.3](#43-scales-units-and-position)). Any other symbol gives no unit (the scale is
still used).

**Translations.** Where the convention places the image in space ([§4.3](#43-scales-units-and-position)),
the translation applies to every level, and is 0 for every axis it does not name.

## 13. Source metadata as JSON

[§5](#5-source-metadata) lists the header's fields and how each becomes a member of `S`. Unless it
says otherwise:

- **Names.** A field's member is named as the NRRD definition names the field, and members appear
  in the order the section lists them. A field the source does not have is absent (not `null`).
  The order of an object's members is not significant: producers compare JSON values
  ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)), and a JavaScript producer
  cannot keep integer-like names in place.
- **Values** become JSON by their kind, as the table says; this document names these types in its
  own tables:

  | kind of value | type | JSON |
  |---|---|---|
  | a text field | <a id="type-text"></a>`Text` | a **text value**: a string, or the object `{"latin1": T}` (below) |
  | a name taken from the source (a key/value pair's key) | <a id="type-name"></a>`Name` | a string, read as a text value is but without the tag: UTF-8 if valid, else ISO 8859-1 |
  | an array of values | `array of T` | an array, in order |

- **Text values.** If a text's bytes are valid UTF-8, the text value is the JSON string they
  encode. Otherwise it is the object `{"latin1": T}`, where `T` is the string in which each byte
  `b` is the code point U+00`bb` (ISO 8859-1, not windows-1252, which some decoders give for that
  label). The tag keeps two byte strings that would read alike apart (`C3 A9` is `"é"`, `E9` is
  `{"latin1": "é"}`), so the bytes can always be recovered.
- **Names from the source.** When two names of one object read alike, the first, in the order the
  convention gives, is kept and the others are left out (their values are not read).

Producers compare these as JSON values: numbers by their values (an integer exactly, every digit),
strings by their characters ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).

Where the convention reads an integer from decimal text (a field's descriptor, [§2](#2-the-header)),
it reads it within the range the NRRD definition declares for the value, or, where it declares
none, within a range the convention sets and says ([§8.2](#82-the-fields)): an integer outside
that range is no value of the format, and the convention reads it as it reads text that is not a
number.

These rules apply to values the convention translates from the source's bytes; it copies no JSON
document of the source.

## 14. Source values as arrays

This convention keeps no source value as an array of `refkv_source`, but for the raw encoding its
array is the data `V` cut as contiguous values are ([§4.1](#41-the-array)), with the chunk limit
`L` = 131072 (2^17) bytes:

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

## 15. The source's bytes

The convention's hierarchy references the bytes it was made from, under `refkv_source`, and
records nothing of how a producer read them: no structure of the source beyond what the
convention presents. A reader that wants a value the hierarchy does not present reads it from
those bytes, by the NRRD definition. The input is a file read as a store
([spec/zarrify.md §1.8](../../spec/zarrify.md#18-files-read-as-stores), [§8](#8-nrrd-profile)), whose
objects are then the files it found, the header file and a detached header's data file, which
the profile probes for, read or not. Every object whose size `s` is not 0, and that no other
entry of the hierarchy references whole (by a range of that object from 0, of `s` bytes, as the
array's one chunk may reference a detached header's data file), is the
entry `refkv_source/objects/<k>`, `k` its key escaped (below), a reference whose single range is
the whole object. The keys of the objects of size 0 are the member `empty` of `refkv_source`'s
source metadata ([§9](#9-attributes)), in ascending order of their UTF-8 bytes, present only when
it is not empty; neither object can be empty ([§8.4](#84-the-data)), and the store is probed, not
listed, so `refkv_source` has no source metadata. So every object is referenced whole, in one
range, by an entry.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/objects/<k>` | object | the reference `(i, 0, s)`, `i` the object's source | an object that no other entry references whole, and whose size `s` is not 0 |

**Escaping.** A last segment that a Zarr reader would take for a node's document does not end a
key under `refkv_source/objects/`: when the last segment of `k` is `zarr.json`, `.zarray` or
`.zgroup` followed by any number (zero included) of `~`, one `~` is appended to it. So
`zarr.json` is kept at `refkv_source/objects/zarr.json~`, `a/.zgroup` at
`refkv_source/objects/a/.zgroup~`, and `zarr.json~` at `refkv_source/objects/zarr.json~~`. The
escape is one to one: a key whose last segment is one of these names followed by at least one
`~` is the object's key with one `~` removed, and every other key is the object's. No Zarr v3 or
Zarr v2 reader then opens a node under `refkv_source/objects/`.

**Checking the source** (informative). The source an archive references may change after it is made:
a file re-published under one name. The source table pins each of these references' sources
([spec/refkv.md §5.1](../../spec/refkv.md#51-pins)), the objects of the file read as a store, with their
sizes alone ([spec/zarrify.md §1.8](../../spec/zarrify.md#18-files-read-as-stores)). A reader that reads any
range of one, a chunk's or this entry's, fails rather than return the bytes of an object whose pin
no longer holds; but a size pin does not tell apart two objects of one size. **An object pinned by
its size alone and replaced by another of the same size is detected only in an archive made with
checksums** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), **Checksums**), which carries the
CRC-32C of each referenced range, each `refkv_source/objects/<k>`'s among them: reading that entry
whole checks the whole file against the bytes the archive was made from, which a size pin does not.
To detect such a replacement, make the archive with checksums.

These entries are references, not nodes.
