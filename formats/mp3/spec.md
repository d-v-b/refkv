# MP3

The Zarr layout of an MP3 file (MPEG-1, MPEG-2 or MPEG-2.5 Layer III audio,
`.mp3`), and the translation of its stream parameters and tags into JSON.
The rules it shares with refkv's other conventions are stated for it in
[Part 3](#part-3-the-conventions-general-rules). How
refkv produces this layout as a reference store, and which files it accepts,
is the MP3 profile, [Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `b6cb0047-9448-4fdc-b03e-10dd3d6aa829` ·
Schema: [schema.json](schema.json)

Changes: [changes/mp3/](changes/), one file per change.

Added 2026-10-21.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

An MP3 file is not an image: the hierarchy holds the decoded audio as one array of samples, with no
OME-NGFF metadata. The samples stay in the file as MPEG frames; the array's
codec decodes them when a chunk is read.

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§12](#12-the-sources-bytes)), so what the layout does not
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
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), its attributes a [`Declaration`](#type-declaration) and nothing else | the root ([§4](#4-the-layout)): no `ome` member, since the hierarchy is not an image |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"mp3"`, `version` the convention's version, `source.url` the file's URL, `source.size` its size |
| `zarr.json#/attributes/refkv_zarrified/mp3` | attribute | [`Mp3Root`](#type-mp3root) | the root's source metadata ([§5.1](#51-the-root)) |
| `samples/zarr.json` | array | [`Mp3Array`](#type-mp3array) | the decoded samples ([§4.1](#41-the-array)) |
| `samples/c/<q>/0` | chunk | [`Mp3Chunk`](#type-mp3chunk) | every chunk of the array, a run of audio frames ([§8.2](#82-chunks)) |
| `refkv_source/file` | object | [the reference `(0, 0, Z)`](#table-source) | the file's bytes, whole, `Z` its size; present when `Z` is not 0 ([§12](#12-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<q>` | the chunk's index along `time`, in decimal, from 0 to `ceil(N / F) − 1` ([§4.1](#41-the-array)) |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source
metadata of [§5.1](#51-the-root) as the member `"mp3"`; `refkv_source` has no source metadata. Its CMO is:

```json
{
  "uuid": "b6cb0047-9448-4fdc-b03e-10dd3d6aa829",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/mp3/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/mp3/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a MP3 source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"b6cb0047-9448-4fdc-b03e-10dd3d6aa829"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/mp3/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-mp3-v<N>/formats/mp3/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/mp3/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-mp3-v<N>/formats/mp3/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a MP3 source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

There are no other members. The convention's version is in the URLs, and changes as
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**, says.

The root's attributes are `zarr_conventions` and `refkv_zarrified` and
nothing else: there is no `ome` member, since the hierarchy is not an image.
The array has no attributes.

## 2. Frames

An MP3 file is a sequence of **frames**, each a 4-byte **header** followed by
the frame's data, with tags ([§3](#3-tags)) before the first frame and after
the last. The header's bits, most significant first (byte 0 first):

| bits | field | values |
|---|---|---|
| 31–21 | sync | all ones (`FF Ex` to `FF Fx`) |
| 20–19 | version | `00` MPEG-2.5, `01` reserved, `10` MPEG-2, `11` MPEG-1 |
| 18–17 | layer | `00` reserved, `01` Layer III, `10` Layer II, `11` Layer I |
| 16 | protection | `0`: a 16-bit CRC follows the header; `1`: none |
| 15–12 | bitrate index | 0 free format, 15 invalid; else a table entry |
| 11–10 | sample rate index | 3 invalid; else a table entry |
| 9 | padding | the frame is one byte longer |
| 8 | private | |
| 7–6 | channel mode | `00` stereo, `01` joint stereo, `10` dual channel, `11` mono |
| 5–4 | mode extension | |
| 3 | copyright | |
| 2 | original | |
| 1–0 | emphasis | |

A header is **valid** when its sync is all ones, its version and layer are
not reserved, its bitrate index is from 1 to 14 and its sample rate index is
from 0 to 2. (A free-format header is one that is valid but for a bitrate
index of 0.) The header gives the **channel count** `C`, 1 for mono and 2 otherwise, and,
by version, these values; the frame's length is in integer division, with `b` the bitrate
in bits per second, `r` the sample rate and `p` the padding bit. Layer I and II frames,
which the profile rejects, have their own bitrate tables and lengths:

| value | MPEG-1 | MPEG-2 | MPEG-2.5 |
|---|---|---|---|
| the **sample rate**, by sample rate index 0, 1, 2 | 44100, 48000, 32000 | 22050, 24000, 16000 | 11025, 12000, 8000 |
| the Layer III **bitrate** in kbps, by bitrate index 1 to 14 | 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320 | 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160 | MPEG-2's |
| the Layer II bitrate | 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384 | Layer III's | Layer III's |
| the Layer I bitrate | 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448 | 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256 | MPEG-2's |
| the Layer III frame's **length** `L` in bytes, header included | `144 × b / r + p` | `72 × b / r + p` | `72 × b / r + p` |
| the Layer II frame's length | `144 × b / r + p` | `144 × b / r + p` | `144 × b / r + p` |
| the Layer I frame's length | `(12 × b / r + p) × 4` | `(12 × b / r + p) × 4` | `(12 × b / r + p) × 4` |
| the **samples per channel** `S` a Layer III frame decodes to | 1152 | 576 | 576 |

A Layer III frame is its header, the 2-byte CRC when the protection bit is
0, the **side information** (MPEG-1: 17 bytes for mono, 32 otherwise;
MPEG-2 and 2.5: 9 for mono, 17 otherwise), and the **main data** that fills
the rest of the frame, `M = L − 4 − 2 × crc − side` bytes. A frame's own
audio may begin before its main data, in the main data of earlier frames (the
**bit reservoir**): the side information's `main_data_begin` says how many
bytes back, at most 511 for MPEG-1 and 255 for MPEG-2 and 2.5. So a frame
cannot be decoded alone; [§4.1](#41-the-array) says what a chunk holds so
that it can be.

Two frames are of **one stream** when they agree on the version, the layer,
the sample rate and the channel count. The bitrate, the padding, the
protection and the channel mode may differ from frame to frame (a variable
bitrate stream; joint stereo).

**The info frame.** An encoder may start the stream with a frame that holds
no audio but a tag describing the stream: a **Xing** or **Info** tag (the
ASCII `Xing` or `Info` right after the side information, that is at offset
`4 + 2 × crc + side` of the frame), followed by a 32-bit big-endian flags
word and, for each flag bit set, in this order:

| flag bit | field |
|---|---|
| 0 | the frame count, 32-bit big-endian |
| 1 | the byte count, 32-bit big-endian |
| 2 | a 100-byte seek table |
| 3 | a quality indicator, 32-bit big-endian |

A **LAME tag** may follow: a 9-byte encoder version
(`LAME3.100`, `Lavc61.19`), then its fields, among them at offset 21 from
the version's start the encoder **delay** (12 bits) and **padding** (12
bits) in samples. A **VBRI** tag is the ASCII `VBRI` at offset 36 of the
frame, followed by these fields, all big-endian:

| field | size |
|---|---|
| the version | 16-bit |
| the delay | 16-bit |
| the quality | 16-bit |
| the byte count | 32-bit |
| the frame count | 32-bit |

The convention does
not count an info frame as audio ([§4.1](#41-the-array)) and records its
fields ([§5.1](#51-the-root)).

## 3. Tags

An **ID3v2 tag** at the start of the file is its 10-byte header; then `size` bytes of frames
and padding; then, when bit 4 (`10`) of the flags is set, a 10-byte footer. A file may hold
several, one after the other. The convention does not decode the tag's frames. The header:

| bytes | field |
|---|---|
| 3 | `ID3` |
| 2 | the version: the major version and the revision |
| 1 | the flags |
| 4 | the **syncsafe** size: each byte below `80`; the size is their 7-bit values, most significant first |

An **ID3v1 tag** is the last 128 bytes of the file when they start with
`TAG`, followed by these fields:

| field | bytes |
|---|---|
| the title | 30 |
| the artist | 30 |
| the album | 30 |
| the year | 4 |
| the comment | 30; in ID3v1.1, when its byte 28 is NUL, byte 29 is the track number |
| the genre | 1 |

An **APE tag** ends with a 32-byte footer, right before the ID3v1 tag or at
the end of the file:

| bytes | field |
|---|---|
| 8 | `APETAGEX` |
| 4 | the version, 32-bit little-endian |
| 4 | the size (the items and the footer, not the header), 32-bit little-endian |
| 4 | the item count, 32-bit little-endian |
| 4 | the flags, 32-bit little-endian; bit 31: the tag also has a 32-byte header before its items |
| 8 | reserved |

The tag is `size` bytes, plus 32 when it has
a header, ending at the footer's end; a footer whose tag would start before
the first byte after the ID3v2 tags, or whose size is below 32, is not an
APE tag. The convention does not decode the items.

## 4. The layout

The hierarchy is a group at the root with one array at path `samples`: the
root `zarr.json` is `{"zarr_format": 3, "node_type": "group", "attributes":
A}`, where `A` has `zarr_conventions` and `refkv_zarrified` ([§1](#1-declaration)) and
nothing else.

### 4.1 The array

The **audio frames** are the stream's frames in file order, numbered from 0,
without the info frame ([§2](#2-frames)); `N` is their count ([§8.1](#81-the-stream)
says which frames those are). Every audio frame has the stream's `S`
and `C`. With **`F = 256` frames per chunk**, chunk `q` holds the audio frames `q × F` to
`min(N, (q + 1) × F) − 1`, which are **its frames**; the last chunk may hold fewer than `F`,
and is padded to the chunk shape by the codec. The chunk grid is regular; the chunk keys are
`samples/c/<q>/0`.

<a id="type-mp3array"></a>**`Mp3Array`**, the array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument)
([§10](#10-arrays)'s, its fill value 0) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[N × S, C]`: the samples per channel, then the channels |
| `data_type` | string | required | `"float32"` |
| `chunk_grid` | object | required | regular, its chunk shape `[F × S, C]` |
| `codecs` | array of object | required | `[{"name": "refkv.stream", "configuration": {"format": "mp3"}}]` ([§13](#13-coded-streams)): a [`StreamConfiguration`](#type-streamconfiguration) with no `setup` |
| `dimension_names` | array of string | required | `["time", "channel"]` |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

A chunk is a [`StreamChunk`](#type-streamchunk), a `refkv.stream` chunk of MP3 frames: its own frames, each
placed at its `S` samples from the chunk's start, after its **lead-in**,
the frames before its first frame that a decoder needs to have decoded so
that it decodes the chunk's frames as a decoder of the whole stream does
([§8.2](#82-chunks) says which). The lead-in's frames
supply the bit reservoir and the overlap state of the filter bank for the
chunk's frames, and their own output is dropped.

### 4.2 The samples

Sample `i` of channel `c` is the output of a Layer III decoder, as ISO/IEC
11172-3 and 13818-3 define it, decoding the audio frames one after the
other from the first (the frames alone: not the bytes between them), as a
binary32 number, the `i`th sample it produces for channel `c`, from −1 to
1 (a decoder's output before any conversion to integers); the decoder starts with an empty
bit reservoir and a zero filter-bank state, and its first frame's output is
what it is (the stream's encoder delay and the decoder's own delay, about
529 samples, are in the array; neither is trimmed). The samples of a frame
are its `S` outputs; a frame the decoder cannot decode (its reservoir
reaches before the first audio frame) gives zeros. Two conforming decoders
may differ in the last bits of a sample (the standards allow it); the
convention does not say which decoder a reader uses, so long as it decodes
`refkv.stream` ([§13](#13-coded-streams)), and
[spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence) compares
references, not samples.

The sample rate is `sample_rate` of [§5.1](#51-the-root); sample `i` is at
`i / sample_rate` seconds from the stream's start.

## 5. Source metadata

The root's source metadata `S` ([§9](#9-attributes))
is an [`Mp3Root`](#type-mp3root), an object with the members of [§5.1](#51-the-root), in that order,
translated by [§11](#11-source-metadata-as-json).
Everything else the file holds is in its bytes, which the hierarchy references at
`refkv_source/file` ([§12](#12-the-sources-bytes)).

### 5.1 The root

<a id="type-mp3root"></a>**`Mp3Root`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"MPEG-1"`, `"MPEG-2"` or `"MPEG-2.5"`, the stream's |
| `layer` | integer | required | 3 |
| `sample_rate` | integer | required | the stream's, in Hz |
| `channels` | integer | required | `C` |
| `channel_mode` | string | required | the first audio frame's: `"stereo"`, `"joint_stereo"`, `"dual_channel"` or `"mono"` |
| `samples_per_frame` | integer | required | `S` |
| `frames` | integer | required | `N`, the audio frames |
| `samples` | integer | required | `N × S` |
| `duration` | number | required | `N × S / sample_rate`, in seconds, as a number |
| `bitrate_mode` | string | required | `"constant"` when every audio frame has the same bitrate index, else `"variable"` |
| `bitrate_kbps` | integer or null | required | that bitrate in kbps, or `null` when variable |
| `crc_frames` | integer | required | how many audio frames have the protection bit 0 (a CRC) |
| `info` | [`Mp3Info`](#type-mp3info) | optional | when the stream starts with an info frame ([§2](#2-frames)); absent when there is none |
| `id3v2` | array of [`Mp3Id3v2`](#type-mp3id3v2) | optional | one object per ID3v2 tag at the start, in order; absent when there is none |
| `id3v1` | [`Mp3Id3v1`](#type-mp3id3v1) | optional | when the file ends with an ID3v1 tag; absent otherwise |
| `ape` | [`Mp3Ape`](#type-mp3ape) | optional | when the file has an APE tag; absent otherwise |
| `stray_bytes` | integer | required | the bytes between the ID3v2 tags and the trailing tags that are in no frame (junk between frames, a truncated last frame, bytes after the last frame) |

<a id="type-mp3info"></a>**`Mp3Info`**, the info frame's fields:

| member | type | presence | value |
|---|---|---|---|
| `tag` | string | required | `T`: `"Xing"`, `"Info"` or `"VBRI"` |
| `frames` | integer or null | required | the frame count the tag holds, `null` when it does not (a Xing or Info flag bit clear; a value past the frame's end) |
| `bytes` | integer or null | required | the byte count, likewise |
| `quality` | integer or null | required | the quality, likewise |
| `encoder` | string or null | required | the LAME tag's 9-byte version as text: its bytes up to the first NUL, when there is at least one, they are printable ASCII (`20` to `7E`) and the first is not a space, trailing spaces removed (`LAME3.99r`, `LAME4.0`, `Lavc63.1.`), else `null`; `null` for a VBRI tag |
| `delay` | integer or null | required | the LAME tag's encoder delay, `null` without an encoder or when the frame ends before it; for a VBRI tag, the tag's |
| `padding` | integer or null | required | the LAME tag's encoder padding, `null` without an encoder or when the frame ends before it; `null` for a VBRI tag |

<a id="type-mp3id3v2"></a>**`Mp3Id3v2`**, an ID3v2 tag's header:

| member | type | presence | value |
|---|---|---|---|
| `version` | array of integer | required | `[major, revision]`, the header's bytes 3 and 4 |
| `flags` | integer | required | its flags byte |
| `size` | integer | required | its size field |
| `footer` | boolean | required | whether it has a footer |

<a id="type-mp3id3v1"></a>**`Mp3Id3v1`**, the ID3v1 tag's fields:

| member | type | presence | value |
|---|---|---|---|
| `title` | [`Text`](#type-text) | required | the field's bytes up to its first NUL, as a text value |
| `artist` | [`Text`](#type-text) | required | likewise |
| `album` | [`Text`](#type-text) | required | likewise |
| `year` | [`Text`](#type-text) | required | likewise |
| `comment` | [`Text`](#type-text) | required | likewise |
| `track` | integer or null | required | the track number of an ID3v1.1 tag (byte 28 of the comment NUL and byte 29 not), or `null` |
| `genre` | integer | required | the genre byte |

<a id="type-mp3ape"></a>**`Mp3Ape`**, the APE tag's:

| member | type | presence | value |
|---|---|---|---|
| `version` | integer | required | `v`, the footer's version |
| `size` | integer | required | the tag's whole size (header included) |
| `items` | integer | required | the footer's item count |

`version` to `crc_frames` are derived from the frames, so that a reader
need not read a header; the tags' fields are there so that a reader finds
the stream's description and the file's labels without decoding the tags.
The ID3v2 and APE tags' items are left in the file, not decoded.

## 6. Example

A mono MPEG-2 stream at 16 kHz and 32 kbps of 22 frames and no tags, at
`https://example.org/clip.mp3` (the fixture
`formats/mp3/fixtures/mp3_mpeg2_mono_16k.mp3`, 3168 bytes of frames of 144 bytes),
has this root `zarr.json`:

```json
{
  "zarr_format": 3,
  "node_type": "group",
  "attributes": {
    "zarr_conventions": [{
      "uuid": "b6cb0047-9448-4fdc-b03e-10dd3d6aa829",
      "schema_url": "https://d-v-b.github.io/refkv/conventions/mp3/schema.json",
      "spec_url": "https://d-v-b.github.io/refkv/conventions/mp3/",
      "name": "refkv_zarrified",
      "description": "The Zarr layout of a MP3 source zarrified by refkv, and the source's metadata"
    }],
    "refkv_zarrified": {
      "profile": "mp3",
      "version": 0,
      "source": {"url": "https://example.org/clip.mp3", "size": 3168},
      "mp3": {
        "version": "MPEG-2",
        "layer": 3,
        "sample_rate": 16000,
        "channels": 1,
        "channel_mode": "mono",
        "samples_per_frame": 576,
        "frames": 22,
        "samples": 12672,
        "duration": 0.792,
        "bitrate_mode": "constant",
        "bitrate_kbps": 32,
        "crc_frames": 0,
        "stray_bytes": 0
      }
    }
  }
}
```

Its array `samples/zarr.json` has the shape `[12672, 1]`, the chunk shape
`[147456, 1]` (256 frames of 576 samples), the data type `float32`, the codecs
`[{"name": "refkv.stream", "configuration": {"format": "mp3"}}]` and the
dimension names `["time", "channel"]`. The one chunk, `samples/c/0/0`, is an
88-byte literal, the header (`16 90 01 02 90 01 80 09 ...`: the count 22, then
each frame's size 144 and its position's step, 1 for the first and 576 for
each after it), then the range `(0, 3168)` of source 0: every frame, no
lead-in. Read with 4 frames a chunk instead (as the tests
do), chunk 3 holds frames 12 to 15, and its range is `(1152, 1152)`: it
starts at frame 8, since the lead-in is frames 10 and 11, the two before
the chunk, and before them frames 8 and 9, whose main data (131 bytes each:
`144 − 4 − 9`) holds 262 bytes, at least the 255-byte reservoir of MPEG-2.
Its header places frames 8 to 11 at −1 and frames 12 to 15 at 0, 576, 1152
and 1728.

## 7. What the layout does not express

This section is informative.

- **Gapless playback.** The encoder delay and padding of a LAME tag say
  which samples at the start and the end are the encoder's, not the
  recording's; players trim them. The array holds every decoded sample and
  records the two counts in `info`, so a reader that wants the recording
  alone drops `delay + 529` samples at the start (529 being a decoder's own
  delay) and `padding − 529` at the end, as players do.
- **The tags' items.** An ID3v2 tag's frames (title, artist, cover art,
  lyrics) and an APE tag's items are left in the file and not
  decoded; `id3v1` is, as it is fixed-width.
- **Per-frame values.** The bitrate, padding and channel mode of each
  frame, and the seek table of a Xing tag, are in the frames and the info
  frame in the file, not in the root.
- **The decoder.** Which decoder, and whether it uses the gapless
  information or the seek table, is the reader's choice; the convention
  says what the samples are, to the accuracy the standards allow.
- **A broken reservoir.** A frame whose bit reservoir reaches into frames
  the stream does not hold (two streams cut and joined, a frame lost)
  decodes as the reader's decoder has it: some decoders skip it, which
  shifts the samples of its chunk by a frame; others give noise or
  silence for it. Only the stream's first frames, which have no earlier
  frames, are such frames in a well-formed file.

# Part 2. The profile

The MP3 profile of [spec/zarrify.md](../../spec/zarrify.md) is [§8](#8-mp3-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 8. MP3 profile

### 8.1 The stream

The input is an MP3 file, which its **signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/mp3/profile.json](../../formats/mp3/profile.json)) chose: bytes
0–2 of `H` are `49 44 33` (`ID3`), or bytes 0–3 are an MPEG audio frame header: bits 31–21 all
ones, bits 20–19 not `01`, bits 18–17 not `00`, bits 11–10 not `11` ([the convention
§2](#2-frames); any layer and bitrate index). The whole file is read: an MP3 file has
no index, and each frame's header gives the next.

**Checks.** A zarrifier MUST reject the input unless all of these hold, checked in this
order:

- **Size:** the file is at least 4 bytes.
- **ID3v2 tags:** for each tag at the start (`ID3` at offset 0, and again
  at the end of each tag): the file has its 10-byte header; its four size
  bytes are each below `80`; and the tag, footer included, ends within the
  file.
- **The stream:** the file has a first confirmed frame (below), and it is
  Layer III. A Layer I or Layer II first frame rejects by name
  (`MPEG-2 Layer II (the frame at 0) is not supported: only Layer III is`).
- **One stream:** no confirmed frame changes the version, the layer, the
  sample rate or the channel count of the stream (the first confirmed
  frame's): `the frame at 2016 changes the sample rate from 16000 to 22050`.
- **Audio:** at least one audio frame. Without one, the input is rejected
  as `free-format bitrate (the frame header at <offset>) is not supported`
  when the scan met a free-format header (the first one), else as `no MPEG
  audio frames`.

**Tags.** The ID3v2 tags are those at the start, one after the other, each
as [the convention §3](#3-tags) measures it; `A` is the offset after the last
(0 without one). The ID3v1 tag is the last 128 bytes when they start with
`TAG` and lie at or after `A`; `E` is its offset, else the file's size. An
APE footer ending at `E`, whose tag ([the convention §3](#3-tags)) is at
least 32 bytes and starts at or after `A`, makes the tag end at `E` and
moves `E` to the tag's start. The frames are scanned in `[A, E)`.

**Frames.** The scan keeps a position `p`, from `A`, and the **stream**
(the first confirmed frame's version, layer, sample rate and channel
count; none at first). At `p`, when `p + 4 ≤ E` and the header at `p` is
valid ([the convention §2](#2-frames)), with its frame length `L`, the
frame **fits** when `p + L ≤ E`; it is **consistent** when there is no
stream yet or it is of the stream; the **next header** is valid and of the
same stream as this header when `p + L + 4 ≤ E` and the 4 bytes at `p + L`
are a valid header that agrees with this one on the version, layer, sample
rate and channel count. The frame is **confirmed** when it fits and one of
these holds:

- it is **chained** (the previous confirmed frame ended at `p`) and
  consistent;
- there is no stream yet and `p + L = E` (a file of one frame);
- the next header is valid and of the same stream as this header.

A confirmed frame that is not consistent rejects the input (the one-stream
check); the first confirmed frame sets the stream (the Layer III check). A
confirmed frame is a frame: `p` moves to `p + L`, and the next frame is
chained. Otherwise, or when the header at `p` is not valid, `p` moves to
`p + 1` and the next frame is not chained. The scan ends when `p + 4 > E`.
A valid header that is not confirmed, a frame that does not fit (the last
frame, truncated), and every byte between confirmed frames are not frames.

**The info frame.** The first confirmed frame is the **info frame** when it
holds a Xing, Info or VBRI tag ([the convention §2](#2-frames)); it is not
an audio frame. Every other confirmed frame is an audio frame, numbered
from 0 in order.

So the scan accepts a frame reached by the chain without looking ahead,
as decoders do; a frame found after junk (or the first) needs the next
frame to agree with it, so that a sync in junk is not a frame; a parameter
change is only taken for one when two frames of the new parameters follow
each other; and trailing junk, a truncated last frame and a tag the
convention does not know are bytes between or after frames.

### 8.2 Chunks

The array has `ceil(N / F)` chunks, `F = 256`, chunk `q` holding the audio
frames `a = q × F` to `b − 1`, `b = min(N, a + F)`
([the convention §4.1](#41-the-array)). Every chunk is present. Chunk `q`, at
`samples/c/<q>/0`, is the `refkv.stream` chunk, an [`Mp3Chunk`](#type-mp3chunk)
([§13](#13-coded-streams)) of the audio frames `l` to
`b − 1`, as a literal range for its header and ranges of source 0 for the
frames: frame `j`'s position is −1 when `j < a`, and `(j − a) × S`
otherwise. `l` is the first frame of the **lead-in**:
   `l = a` for the first chunk (`a = 0`); otherwise `l` is the greatest
   index at most `a − 2` such that the main data of frames `l` to `a − 3`
   ([the convention §2](#2-frames), `M` of each) sums to at least `R`,
   where `R = 511` for MPEG-1 and `255` for MPEG-2 and 2.5, or `l = 0` when
   no index does.

<a id="type-mp3chunk"></a>**`Mp3Chunk`**, chunk `q`, of the audio frames `l` to `b − 1`:

| part | range | presence | value |
|---|---|---|---|
| the header | literal | required | the [`StreamChunk`](#type-streamchunk) header: the frames' count `b − l`, then, for each frame `j` from `l`, its length and its position, −1 when `j < a` and `(j − a) × S` otherwise |
| the frames | source ranges `(0, offset, length)` | required | frames `l` to `b − 1`, in order, each its offset and length `L` in the file; a frame that starts where the one before it ends extends that one's range ([§13](#13-coded-streams)) |

So the lead-in is the two frames before the chunk, and before them the
fewest frames whose main data holds the largest bit reservoir the version
allows: a decoder that decodes the lead-in holds the reservoir the two
frames need, the two frames give it the filter bank's overlap and the
synthesis state the chunk's first frame needs (the frame before it in
MPEG-1, where a frame has two granules; the two frames before it in MPEG-2
and 2.5, where a frame has one), and the chunk's frames then decode as
they do in the stream. Decoding the lead-in costs a few frames' work per
chunk and no extra reads. The bytes between frames are in no range
([§13](#13-coded-streams) says why).

The ranges lie within the file (frames are found within `[A, E)`). The
output has no data sources: its source table is source 0 alone. The archive
has no other entries than the root's and the array's `zarr.json`, the
array's chunks, and the reference to the file's bytes, `refkv_source/file`
([§12](#12-the-sources-bytes)).

### 8.3 Summary

This section is informative. Both implementations print a one-line JSON
summary, with these members:

| member | value |
|---|---|
| `version` | the stream's version |
| `sampleRate` | the sample rate |
| `channels` | the channel count |
| `frames` | the audio frames |
| `samples` | the samples per channel |
| `duration` | in seconds |
| `bitrate` | in kbps, or `"variable"` |
| `chunkFrames` | `F` |
| `chunks` | the number of the array's chunks |
| `info` | the info frame's tag, or `null` |
| `tags` | those of `"id3v2"`, `"id3v1"` and `"ape"` the file has, in that order |
| `strayBytes` | the stray bytes |

### 8.4 The description

This section is not part of the convention: nothing it specifies is written in an output. The
parser returns, beside the IR, a **description** of the file: what it found of the source, for a
projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). It holds none of an output's
decisions: the frames of a chunk and the lead-ins ([§8.2](#82-chunks)), and the array's data type,
shape, chunks and codecs ([§4.1](#41-the-array)) are the projection's. Its JSON Schema is
[`mp3/description.json`](description.json). It is a JSON object with these members:

| member | value |
|---|---|
| `version` | the stream's version, `"MPEG-1"`, `"MPEG-2"` or `"MPEG-2.5"` ([§2](#2-frames)) |
| `layer` | 3 |
| `sample_rate` | the stream's, in Hz |
| `channels` | `C` |
| `channel_mode` | the first audio frame's: `"stereo"`, `"joint_stereo"`, `"dual_channel"` or `"mono"` |
| `samples_per_frame` | `S` |
| `frames` | `N`, the audio frames, the info frame not among them |
| `kbps` | each audio frame's bitrate in kbps, in order |
| `crc_frames` | how many audio frames have the protection bit 0 (a CRC) |
| `main_data` | each audio frame's main data, `M`, in bytes ([§2](#2-frames)), in order |
| `info` | the info frame's fields, an [`Mp3Info`](#type-mp3info), or null when the stream starts with none |
| `id3v2` | each ID3v2 tag's header at the start, an [`Mp3Id3v2`](#type-mp3id3v2), in order |
| `id3v1` | the ID3v1 tag's fields, an [`Mp3Id3v1`](#type-mp3id3v1), or null |
| `ape` | the APE tag's, an [`Mp3Ape`](#type-mp3ape), or null |
| `stray_bytes` | the bytes between the ID3v2 tags and the trailing tags that are in no frame |
| `elements` | the ids of IR elements ([formats/mp3/source-model.md](source-model.md)) by name: `frames`, the first audio frame's `data` element, which the others follow; `info`, the info frame's value, and `id3v1`, the ID3v1 tag's, each null when the file has none |

The root's source metadata of [§5.1](#51-the-root) follows from the description: `bitrate_mode`
and `bitrate_kbps` from `kbps`, `samples` and `duration` from `frames`, `samples_per_frame` and
`sample_rate`, and the other members as the description gives them. The projection reads them so,
and makes **refkv's plan** of the file from the description alone: `chunk_frames`, `F`, and
`leads`, the first frame `l` of each chunk's lead-in, from `main_data` and `version`
([§8.2](#82-chunks)). The plan belongs to refkv's convention, not to the IR; the array's chunks are
read from it.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 9. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in this
convention, none does ([§1](#1-declaration)). A node that declares it has, in its attributes, the
members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) | required | the property (below) |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "mp3", "version": N, "source": {"url": "<U>", "size": Z}, "mp3": S}
```

`N` is the convention's version, and `S` is the root's **source metadata**, an object whose
content [§5](#5-source-metadata) specifies: what the file's frames and tags hold, translated by
[§11](#11-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"mp3"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"mp3"` | [`Mp3Root`](#type-mp3root) | required | `S`, the root's source metadata ([§5.1](#51-the-root)) |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the file |
| `size` | integer | required | `Z`, the file's size in bytes, after `url` ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§12](#12-the-sources-bytes)) |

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
keeps neither, so the node's `zarr.json`, which exists only when it has source metadata or arrays,
does not exist. The references to the source's bytes are under it, as keys that are not nodes
([§12](#12-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where the convention places them:

| member | defined by | on |
|---|---|---|
| `zarr_conventions` | [`Declaration`](#type-declaration) | the root, which declares the convention |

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
`<array path>/c/<i0>/<i1>/...`. A chunk whose data the file does not contain has no entry (it reads
as the fill value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, which this convention gives ([§4.1](#41-the-array)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | `0` |
| `codecs` | array of object | required | the codec below |
| `dimension_names` | array of string | required | the axes' names, in order: this convention's own ([§4.1](#41-the-array)) |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json`, the root's:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | a [`Declaration`](#type-declaration) ([§9](#9-attributes)) |

This document names its array's type, [`Mp3Array`](#type-mp3array), after this one, by the members
it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape, `codecs`, `dimension_names` and
`attributes`); the members it does not name are as here.

**Codecs.** `codecs` is one codec, `refkv.stream`, of [§13](#13-coded-streams).

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own, or refkv's own, which are named `refkv.<codec>`:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `refkv.stream` | refkv | refkv | [§13](#13-coded-streams) |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says: none decodes a run of frames after their lead-in ([§13](#13-coded-streams)). refkv's Python
package provides its own codecs to zarr-python through the `zarr.codecs` entry points.

## 11. Source metadata as JSON

[§5](#5-source-metadata) lists the file's fields and how each becomes a member of `S`. Unless it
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
  | a text field | <a id="type-text"></a>`Text` | a **text value**: a string, or the object `{"latin1": T}` (below) |
  | an array of values | `array of T` | an array, in order |

- **Text values.** A fixed-size character field's text is its bytes up to the first NUL (all of
  them if there is none). If the bytes are valid UTF-8, the text value is the JSON string they
  encode. Otherwise it is the object `{"latin1": T}`, where `T` is the string in which each byte
  `b` is the code point U+00`bb` (ISO 8859-1, not windows-1252, which some decoders give for that
  label). The tag keeps two byte strings that would read alike apart (`C3 A9` is `"é"`, `E9` is
  `{"latin1": "é"}`), so the bytes can always be recovered.

Producers compare these as JSON values: numbers by their values (an integer exactly, every digit),
strings by their characters ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).

An `Integer` past 2^53 − 1 in magnitude has more digits than a binary64 value holds, so a consumer
that needs its exact value parses integers as big integers. In JavaScript, `JSON.parse` with a
reviver that turns into a `BigInt` only a number whose source text (`context.source`) matches
`^-?(0|[1-9][0-9]*)$` and that lies outside −(2^53 − 1) to 2^53 − 1 (any other number, one with a
fraction or an exponent among them, stays a binary64); an engine whose `JSON.parse` gives a reviver
no source text needs a lossless JSON parser instead. Python's `json` module reads every integer
exactly. An integer of the source's binary fields is within its field's width.

## 12. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by the format's own
specification. An MP3 source is a file ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): the entry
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
below it would reject the input; this convention presents none there, its only nodes being the root
and `samples` ([§4](#4-the-layout)).

## 13. Coded streams

An MP3 encoder codes each frame into a run of bytes that a decoder can only decode after the frames
it depends on: an MP3 frame's bit reservoir reaches into the frames before it ([§2](#2-frames)). A
chunk of the stream's samples therefore holds the frames it decodes to and the frames before them
that a decoder must decode first, its **lead-in**. The array-to-bytes codec `refkv.stream` decodes
such a chunk.

**The codec.** `{"name": "refkv.stream", "configuration": C}`, where `C` is a
<a id="type-streamconfiguration"></a>**`StreamConfiguration`**:

| member | type | presence | value |
|---|---|---|---|
| `format` | string | required | the coding of the frames: `"mp3"` (MPEG-1, 2 or 2.5 Layer III frames) |

There are no other members: MP3 has no decoder configuration (`setup`).

<a id="type-streamchunk"></a>**A chunk's bytes** (a **`StreamChunk`**) are a header, then the
frames, in this order:

| part | encoding | value |
|---|---|---|
| count | varint | `n`, the frames' count |
| for each frame, in the order of the frames | varint, then zigzag varint | its `size`, then its `position` less the previous frame's (the first frame's less −1) |
| the frames | bytes | the `n` frames, each `size` bytes, one after the other, in decode order |

A **varint** is an unsigned integer as protobuf encodes it, 7 bits a byte, the least significant
first, the high bit set on every byte but the last; a **zigzag varint** is the varint of `2d` for
`d ≥ 0` and of `−2d − 1` for `d < 0`. So a lead-in frame (−1 after −1) costs one byte for its
position, and a frame whose output follows the one before it (`s` samples on) one or two. A header
that ends inside a varint, or whose sizes do not add up to the bytes after it, is an error.

**Decoding a chunk.** A Layer III decoder, in its initial state, is given the frames in order, one
frame each time. Each frame decodes to `s` samples of each channel (`S` of
[§2](#2-frames)). The output of frame `k` goes to
the chunk's rows from `position[k]` on, along the array's first axis: the `s` rows from
`position[k]`, `[s, channels]`. A frame of position −1 is decoded and its output dropped: it is the
chunk's lead-in. Every row no frame fills is the fill value: the rows past the array's end in its
last chunk, and the rows of a frame the decoder gives no output for. An output that does not fit
its rows, or whose shape is not the array's, is an error. The outputs are the decoder's own
samples, with no conversion: `float32`.

The outputs are placed by the frame each comes from, whatever order the decoder gives them in. A
decoder that cannot say which frame an output comes from does not decode this codec. Nor does one
whose output for a frame depends on more than a bounded run of the frames before it, such as
ffmpeg's fixed-point MP3 decoder, which carries its rounding error from frame to frame, so a chunk
it decodes from the lead-in differs from the stream by a unit here and there. ffmpeg's float MP3
decoder (through PyAV) decodes it.

**Determinism.** A chunk decodes to the same values every time, and to the values a decoder of the
whole stream gives.

**Producing a chunk.** This convention says which frames are a chunk's own, where each one's output
goes, and which frames before them are its lead-in ([§8.2](#82-chunks)). A zarrifier writes the
header as a literal range, then the frames as ranges of the source, a frame that starts where the
one before it ends extending that one's range. The bytes between two frames of the source are in no
range, so a decoder never sees them: one that looked for a run of frames to lock onto would drop the
frames before them, and one that reset its state would decode the frame after them from nothing.
The header holds the frames' sizes and positions, which are the source's structure, not its samples
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)).
