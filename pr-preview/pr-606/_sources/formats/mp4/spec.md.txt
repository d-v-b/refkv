# MP4

The Zarr layout of an MP4 or QuickTime file (`.mp4`, `.m4a`, `.m4v`,
`.mov`: ISO/IEC 14496-12, 14496-14 and Apple's QuickTime file format), and
the translation of its boxes and tracks into JSON. The rules it shares with refkv's
other conventions are stated for it in
[Part 3](#part-3-the-conventions-general-rules). How refkv produces this layout as a reference store,
and which files it accepts, is the MP4 profile, [Part 2](#part-2-the-profile)
below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `bbe3f6b9-488d-4d8d-85ce-60a1649dd27e` ·
Schema: [schema.json](schema.json)

Changes: [changes/mp4/](changes/), one file per change.

Added 2026-10-23.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

An MP4 file is not an image. The hierarchy holds each track it zarrifies
as a group: an H.264, HEVC, AV1 or VP9 video track as the Y, U and V planes of its pictures
and their presentation times, a Motion JPEG track as its pictures and their presentation
times, an AAC, MP3 or PCM audio track as its samples. The
pictures and samples stay in the file as coded frames; the arrays' codec,
`refkv.stream` ([§13](#13-coded-streams)) or
`imagecodecs_jpeg`, decodes them when a chunk is read. A PCM track's samples are not coded, and its
chunks are the file's bytes.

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
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), its attributes a [`Declaration`](#type-declaration) and nothing else | the root ([§4](#4-the-layout)): no `ome` member |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"mp4"`, `version` the convention's version, `source.url` the file's URL, `source.size` its size |
| `zarr.json#/attributes/refkv_zarrified/mp4` | attribute | [`Mp4Root`](#type-mp4root) | the root's source metadata ([§5.1](#51-the-root)) |
| `tracks/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes `{}` | the group of the tracks ([§4](#4-the-layout)) |
| `tracks/<id>/zarr.json` | group | [`GroupDocument`](#type-groupdocument), its attributes a [`Declaration`](#type-declaration) and nothing else | a track the profile zarrifies ([§4](#4-the-layout), [§8.2](#82-tracks)) |
| `tracks/<id>/zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `tracks/<id>/zarr.json#/attributes/refkv_zarrified` | attribute | [`NodeProperty`](#type-nodeproperty) | the track's property |
| `tracks/<id>/zarr.json#/attributes/refkv_zarrified/mp4` | attribute | [`Mp4VideoTrack`](#type-mp4videotrack), [`Mp4JpegTrack`](#type-mp4jpegtrack) or [`Mp4AudioTrack`](#type-mp4audiotrack) | the track's source metadata ([§5.2](#52-the-tracks)) |
| `tracks/<id>/<plane>/zarr.json` | array | [`Mp4PlaneArray`](#type-mp4planearray) | a video track's plane ([§4.1](#41-video-tracks)) |
| `tracks/<id>/<plane>/c/<q>/0/0` | chunk | [`Mp4VideoChunk`](#type-mp4videochunk) | every chunk of a plane ([§8.3](#83-chunks)) |
| `tracks/<id>/time/zarr.json` | array | [`Mp4TimeArray`](#type-mp4timearray) | a video or Motion JPEG track's presentation times ([§4.1](#41-video-tracks)) |
| `tracks/<id>/time/c/<k>` | chunk | [`Mp4TimeChunk`](#type-mp4timechunk) | every chunk of `time`, a bytes entry ([§8.3](#83-chunks)) |
| `tracks/<id>/pictures/zarr.json` | array | [`Mp4JpegArray`](#type-mp4jpegarray) | a Motion JPEG track's pictures ([§4.3](#43-motion-jpeg-tracks)) |
| `tracks/<id>/pictures/c/<q>/0/0`, `tracks/<id>/pictures/c/<q>/0/0/0` | chunk | [`Mp4JpegChunk`](#type-mp4jpegchunk) | every chunk of the pictures ([§8.3](#83-chunks)) |
| `tracks/<id>/samples/zarr.json` | array | [`Mp4AudioArray`](#type-mp4audioarray), or [`Mp4PcmArray`](#type-mp4pcmarray) for PCM | an audio track's samples ([§4.2](#42-audio-tracks)) |
| `tracks/<id>/samples/c/<q>/0` | chunk | [`Mp4AudioChunk`](#type-mp4audiochunk), or [`Mp4PcmChunk`](#type-mp4pcmchunk) for PCM | every chunk of the samples ([§8.3](#83-chunks)) |
| `refkv_source/file` | object | [the reference `(0, 0, Z)`](#table-source) | the file's bytes, whole, `Z` its size; present when `Z` is not 0 ([§12](#12-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<id>` | the track's ID, its `tkhd` box's `track_id`, in decimal |
| `<plane>` | `y`, `u` or `v` |
| `<q>` | the chunk's index along `time`, in decimal, from 0 |
| `<k>` | the chunk's index along `time`, in decimal, from 0 to `ceil(N / 2^17) − 1` |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source
metadata of [§5.1](#51-the-root) as the member `"mp4"`; `refkv_source` has no source metadata. Its CMO is:

```json
{
  "uuid": "bbe3f6b9-488d-4d8d-85ce-60a1649dd27e",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/mp4/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/mp4/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a MP4 source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"bbe3f6b9-488d-4d8d-85ce-60a1649dd27e"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/mp4/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-mp4-v<N>/formats/mp4/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/mp4/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-mp4-v<N>/formats/mp4/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a MP4 source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

There are no other members. The convention's version is in the URLs, and changes as
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**, says.

The root's attributes are `zarr_conventions` and `refkv_zarrified` and
nothing else: there is no `ome` member. Each track's group declares the
convention too, with the track's source metadata of [§5.2](#52-the-tracks).
The arrays have no attributes.

## 2. Boxes

An MP4 file is a sequence of **boxes**. A box is a header, a 32-bit
big-endian `size` and a 4-byte `type`, then its payload: `size` bytes in
all, header included. A `size` of 1 is followed by a 64-bit `largesize`,
the box's size, so the header is 16 bytes; a `size` of 0 makes the box run
to the end of its parent (of the file, for a top-level box). The boxes
whose payload is boxes, the **containers**, are `moov`, `trak`, `mdia`,
`minf`, `stbl`, `edts`, `dinf`, `tref`, `mvex`, a top-level `moof` and a
`traf` in one. Any other box in a `moof` box than `traf`, and any other in a
`traf` box than `tfhd`, `tfdt` and `trun`, is opaque. A full box's payload starts with
a byte of version and 3 bytes of flags. All numbers are big-endian.

The convention reads these boxes. Types are those of refkv's IR
([design/IR.md §3](../../design/IR.md#3-types)); `n` is a table's entry
count, from the box's fields.

| box | fields | table |
|---|---|---|
| `ftyp` | `{major_brand:ascii[4],minor_version:>u4}` | `{brand:ascii[4]}[k]`, the compatible brands |
| `mvhd` | version 0: `{version:u1,flags:u1[3],creation_time:>u4,modification_time:>u4,timescale:>u4,duration:>u4,rate:>i4,volume:>i2,reserved:u1[10],matrix:>i4[9],pre_defined:u1[24],next_track_id:>u4}`; version 1: the times and duration `>u8` | |
| `tkhd` | version 0: `{version:u1,flags:u1[3],creation_time:>u4,modification_time:>u4,track_id:>u4,reserved:>u4,duration:>u4,reserved2:u1[8],layer:>i2,alternate_group:>i2,volume:>i2,reserved3:>u2,matrix:>i4[9],width:>u4,height:>u4}`; version 1: the times and duration `>u8` | |
| `mdhd` | version 0: `{version:u1,flags:u1[3],creation_time:>u4,modification_time:>u4,timescale:>u4,duration:>u4,language:>u2,pre_defined:>u2}`; version 1: the times and duration `>u8` | |
| `hdlr` | `{version:u1,flags:u1[3],pre_defined:>u4,handler_type:ascii[4],reserved:>u4[3]}`, then the name, `cstr` | |
| `elst` | `{version:u1,flags:u1[3],entry_count:>u4}` | version 0: `{segment_duration:>u4,media_time:>i4,media_rate:>i2,media_rate_fraction:>i2}[n]`; version 1: the duration and time `>u8`, `>i8` |
| `stts` | the same | `{sample_count:>u4,sample_delta:>u4}[n]` |
| `ctts` | the same | `{sample_count:>u4,sample_offset:>i4}[n]` |
| `stsc` | the same | `{first_chunk:>u4,samples_per_chunk:>u4,sample_description_index:>u4}[n]` |
| `stsz` | `{version:u1,flags:u1[3],sample_size:>u4,sample_count:>u4}` | `>u4[n]` when `sample_size` is 0, `n` the sample count |
| `stco`, `co64`, `stss` | `{version:u1,flags:u1[3],entry_count:>u4}` | `>u4[n]`, `>u8[n]`, `>u4[n]` |
| `stsd` | the same | the sample entries, boxes |
| `trex` | `{version:u1,flags:u1[3],track_id:>u4,default_sample_description_index:>u4,default_sample_duration:>u4,default_sample_size:>u4,default_sample_flags:>u4}` | |
| `tfhd` | `{version:u1,flags:u1[3],track_id:>u4}`, then, each when its flag is set in this order, `base_data_offset:>u8` (0x1), `sample_description_index:>u4` (0x2), `default_sample_duration:>u4` (0x8), `default_sample_size:>u4` (0x10) and `default_sample_flags:>u4` (0x20), in one record | |
| `tfdt` | version 1: `{version:u1,flags:u1[3],base_media_decode_time:>u8}`; any other: the time `>u4` | |
| `trun` | `{version:u1,flags:u1[3],sample_count:>u4}`, then, each when its flag is set, `data_offset:>i4` (0x1) and `first_sample_flags:>u4` (0x4), in one record | a record of those of `sample_duration:>u4` (0x100), `sample_size:>u4` (0x200), `sample_flags:>u4` (0x400) and `sample_composition_time_offset:>i4` (0x800) whose flags are set, in that order, `[sample_count]`; none when none is |

A **sample entry** of a video track (its handler is `vide`) has the fields
`{reserved:u1[6],data_reference_index:>u2,pre_defined:>u2,reserved2:>u2,pre_defined2:>u4[3],width:>u2,height:>u2,horizresolution:>u4,vertresolution:>u4,reserved3:>u4,frame_count:>u2,compressorname:bytes[32],depth:>u2,pre_defined3:>i2}`,
78 bytes; one of an audio track (`soun`) has
`{reserved:u1[6],data_reference_index:>u2,version:>u2,revision:>u2,vendor:>u4,channel_count:>u2,sample_size:>u2,compression_id:>i2,packet_size:>u2,sample_rate:>u4}`,
28 bytes, followed for a QuickTime sound description of version 1 by
`{samples_per_packet:>u4,bytes_per_packet:>u4,bytes_per_frame:>u4,bytes_per_sample:>u4}`,
and for one of version 2 of type `lpcm` by
`{size_of_struct_only:>u4,audio_sample_rate:>f8,audio_channels:>u4,always_7f000000:>u4,const_bits_per_channel:>u4,format_specific_flags:>u4,const_bytes_per_audio_packet:>u4,const_lpcm_frames_per_audio_packet:>u4}`.
After its fields, a sample entry holds boxes (`avcC`, `hvcC`, `esds`, `pcmC`, `btrt`,
`pasp`, `colr`, and QuickTime's `wave`, which holds an `esds` or `enda` box of its own).
The payload of every other box, and of a sample entry of another handler or
of another sound description of version 2, is opaque.

## 3. Tracks and samples

Each `trak` box of the `moov` box is a **track**, numbered by its order
among them from 0 (its index `T`); its ID is its `tkhd` box's `track_id`.
Its **handler** is the `handler_type` of its first `hdlr` box, the `mdia`
box's (a QuickTime `minf` box holds another, the data handler's). Its
**media timescale** and duration are its `mdhd` box's; its **edit list**
its `elst` box's entries.

A track's **samples**, numbered from 0 in decode order, are given by its
sample table (the `stbl` box): sample `j` is `size(j)` bytes, its `stsz`
box's `sample_size`, or the table's entry `j` when that is 0. The samples
are in chunks: chunk `c` (from 1) starts at entry `c − 1` of `stco` or
`co64`, and holds the `samples_per_chunk` of the `stsc` entry whose
`first_chunk` is the greatest at most `c`, one after the other. Sample `j`'s
**decode time** is the sum of the `sample_delta`s of the samples before it
(`stts` gives each run of samples its delta), and its **presentation time**
its decode time plus its `ctts` offset (0 without a `ctts` box), both in the
media timescale. The offset is signed in either version of the box, as
QuickTime's are and as Apple's encoder writes them, negative ones in a
version 0 box, where ISO/IEC 14496-12 §8.6.1.3 has version 0's unsigned.
The **sync samples** are the samples `stss` names (its entries, less 1), or
every sample of the tables when the track has no `stss` box.

**Fragments.** In a fragmented file the samples go on in `moof` boxes, each
holding `traf` boxes, a **track fragment** of the track whose ID its `tfhd`
box names (ISO/IEC 14496-12 §8.8). A track's samples after those of its tables are its
track fragments', in the file's order, each's in the order of its `trun`
boxes and their tables. Of a sample of a track fragment:

- Its **size**, **duration** and **flags** are, of the first that has one, its entry
  in the `trun` box's table (for the flags of a run's first sample, the run's
  `first_sample_flags` before that); the `tfhd` box's default; and the `trex` box's whose
  `track_id` is the track's, the first of them. Its composition **offset** is its entry's, or 0, and signed
  in either version of the box, as in `ctts`.
- Its **offset** in the file: a track fragment's **base** is the `tfhd` box's `base_data_offset`
  when it has one; else, when its flags have `default-base-is-moof` (0x020000),
  the start of the `moof` box; else the start of the `moof` box for the first track fragment
  of a `moof` box, and where the data of the track fragment before ended for
  another. A run's data starts at the base plus its `data_offset`, or, without one, at the base for
  the first run of a track fragment and where the run before ended for another. Its samples follow each
  other from there. (ffmpeg's demuxer starts a run without a `data_offset` at the base, whichever run it is;
  this document follows ISO/IEC 14496-12 §8.8.8.3.)
- Its **decode time**: the first sample's is the `tfdt` box's `base_media_decode_time`
  when the track fragment has one, and else follows the sample before, as every other
  does: the decode time of the sample before plus its duration. Its **presentation time** is its decode
  time plus its offset.
- It is a **sync sample** unless its flags have `sample_is_non_sync_sample`
  (0x00010000) set or `sample_depends_on` (bits 24 and 25) equal to 1, as ffmpeg's demuxer has
  it: a writer may set the one and not the other.

## 4. The layout

The hierarchy is a group at the root, `{"zarr_format": 3, "node_type":
"group", "attributes": A}`, where `A` has `zarr_conventions` and
`refkv_zarrified` ([§1](#1-declaration)) and nothing else; a group
`tracks`, with no attributes; and, for each track the profile zarrifies
([spec/zarrify.md §8.2](#82-tracks)), a group `tracks/<id>`, `<id>`
the track's ID, which declares the convention with the track's source
metadata, and its arrays below. Every array's `zarr.json` is
[§10](#10-arrays)'s, with the fill value 0.

### 4.1 Video tracks

An H.264, HEVC, AV1 or VP9 track of `N` samples, `W × H` pixels (its sample entry's
`width` and `height`), of `D` bits a sample (its SPS's bit depth, or that of its `av1C` or `vpcC`
box, [§8.2](#82-tracks)), holds
its pictures in **presentation order**: picture `p` is
the sample with the `p`-th smallest presentation time. Its arrays are `y`, `u` and `v`, the
planes of the pictures (`y` alone of a 4:0:0 HEVC track, whose pictures have no chroma), and
`time`, the pictures' presentation times.

**Chunks.** A chunk holds at most
`F = min(256, max(1, floor(2^25 / (W × H × B))))` pictures, `B` the bytes of a sample (1 for
`D` = 8, 2 for more): at most 32 MiB of luma (16 pictures at 1920 × 1080 of 8 bits, 8 of 10),
since a chunk decodes whole. The
chunks are cut at the sync samples' presentation indexes: chunk `q` holds
the pictures `a_q` to `a_{q+1} − 1`, from `a_0 = 0`, where `a_{q+1}` is
`N` when `N − a_q ≤ F`; else the greatest presentation index of a sync
sample that is greater than `a_q` and at most `a_q + F`; else `a_q + F`.
So a chunk holds whole groups of pictures and the next starts with a
sync sample, but where a group longer than `F` is split. A sync sample's
leading pictures (those after it in decode order and presented before
it) are in the chunk before it. Its key is `<plane>/c/<q>/0/0`.

<a id="type-mp4planearray"></a>**`Mp4PlaneArray`**, the `zarr.json` of `y`, `u` and `v`: an
[`ArrayDocument`](#type-arraydocument) with these members, `L_q` the length
of chunk `q`:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[N, H, W]` for `y`; for `u` and `v`, `[N, ceil(H / 2), ceil(W / 2)]` of a 4:2:0 picture and `[N, H, ceil(W / 2)]` of a 4:2:2 one |
| `data_type` | string | required | `"uint8"` when `D` is 8, `"uint16"` when it is 10 or 12 (the decoder's samples, from 0 to 2^D − 1) |
| `chunk_grid` | object | required | when every `L_q` but the last is `L_0` and the last at most `L_0`, the regular grid of chunk shape `[L_0, H, W]` (or the chroma planes' sizes); otherwise the zarr-extensions `rectilinear` grid ([chunk-grids/rectilinear](https://github.com/zarr-developers/zarr-extensions/tree/main/chunk-grids/rectilinear)), exactly `{"name": "rectilinear", "configuration": {"kind": "inline", "chunk_shapes": [T, H, W]}}` (or the chroma planes' sizes), `T` the lengths in order, each run of `r > 1` equal lengths `L` written `[L, r]`, as the CZI convention writes a clipped axis ([zarrify/czi.md §4.3](../czi/spec.md#43-image-arrays)) |
| `codecs` | array of object | required | `[{"name": "refkv.stream", "configuration": {"format": V, "setup": S, "plane": P}}]`, a [`StreamConfiguration`](#type-streamconfiguration), `V` `"h264"` for H.264 and `"hevc"` for HEVC, `S` the base64 of the payload of the sample entry's `avcC` box (H.264) or `hvcC` box (HEVC), and `P` the array's name |
| `dimension_names` | array of string | required | `["time", "y", "x"]` |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

For example, groups
starting at pictures 0, 7, 9, 23 and 40 of 60, with `F = 7`, give
`T = [7, 2, [7, 4], 3, [7, 2], 6]`. zarr-python 3.4 reads such an array
once `zarr.config.set({"array.rectilinear_chunks": True})` is set.

<a id="type-mp4timearray"></a>**`Mp4TimeArray`**, the `zarr.json` of `time`, the pictures'
presentation times, in the media timescale: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[N]` |
| `data_type` | string | required | `"int64"` |
| `chunk_grid` | object | required | regular, its chunk shape `[min(N, 2^17)]` |
| `codecs` | array of object | required | `[{"name": "bytes", "configuration": {"endian": "little"}}, {"name": "gzip", "configuration": {"level": 6}}]` |
| `dimension_names` | array of string | required | `["time"]` |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

Its chunks are bytes entries (the last padded with zeros to
the chunk shape). These are the media timeline's times, as the tables give
them; the edit list, which may shift or cut them on the movie's timeline,
is recorded ([§5.2](#52-the-tracks)) and not applied.

The three planes of a chunk are the same `refkv.stream` chunk: each
decodes the same pictures and keeps its plane.

### 4.2 Audio tracks

An AAC or MP3 track of `N` samples (coded frames), each decoding to `S`
samples of each of its `C` channels (`S` is 1024 for AAC, 2048 for HE-AAC, 1152 for MP3 at
32 kHz and more and 576 below), holds its samples in one array, `samples`:

<a id="type-mp4audioarray"></a>**`Mp4AudioArray`**, the `zarr.json` of `samples` of an AAC or MP3
track: an [`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[N × S, C]` |
| `data_type` | string | required | `"float32"` |
| `chunk_grid` | object | required | regular, its chunk shape `[256 × S, C]`: 256 frames a chunk |
| `codecs` | array of object | required | `[{"name": "refkv.stream", "configuration": {"format": F, "setup": A}}]`, a [`StreamConfiguration`](#type-streamconfiguration), `F` `"aac"` or `"mp3"`, and for AAC `A` the base64 of the AudioSpecificConfig of the sample entry's `esds` box (an MP3 track's configuration has no `setup`) |
| `dimension_names` | array of string | required | `["time", "channel"]` |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

Every decoded sample is in the array, the encoder's priming and padding
included: AAC encoders start a stream with 1024 or 2112 samples of priming,
which the edit list records, and MP3 encoders with their encoder delay.
The samples of an AAC track coded with perceptual noise substitution are
those of [§13](#13-coded-streams): in the
noise bands, a chunk's noise is its own.

A **PCM** track holds `N` frames of `C` channels, `N` its samples' bytes over the bytes of a frame
(so a sample may hold several, and `S` is 1), its samples in one array, `samples`, as
the file stores them:

<a id="type-mp4pcmarray"></a>**`Mp4PcmArray`**, the `zarr.json` of `samples` of a PCM track, `P`
2^18 frames, the samples of a chunk of `Mp4AudioArray` of AAC: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[N, C]` |
| `data_type` | string | required | as [§8.2](#82-tracks)'s table gives: `"uint8"`, `"int8"`, `"int16"`, `"int32"`, `"float32"` or `"float64"` |
| `chunk_grid` | object | required | when `N` is a multiple of `P` or at most `P`, the regular grid of chunk shape `[min(N, P), C]`; otherwise the `rectilinear` grid `{"name": "rectilinear", "configuration": {"kind": "inline", "chunk_shapes": [[[P, r], l], C]}}`, `r` the chunks of `P` and `l` the frames of the last: a chunk of the `bytes` codec is as long as its shape |
| `codecs` | array of object | required | `[{"name": "bytes", "configuration": {"endian": E}}]`, `E` as [§8.2](#82-tracks)'s table gives, or `[{"name": "bytes"}]` for a data type of 1 byte |
| `dimension_names` | array of string | required | `["time", "channel"]` |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

### 4.3 Motion JPEG tracks

A Motion JPEG track of `N` pictures of width `W` and height `H`, each of `C` components (1 or 3),
holds its pictures in one array, `pictures`, in presentation order, a picture a chunk:

<a id="type-mp4jpegarray"></a>**`Mp4JpegArray`**, the `zarr.json` of `pictures`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[N, H, W]` for one component, `[N, H, W, 3]` for three |
| `data_type` | string | required | `"uint8"` |
| `chunk_grid` | object | required | regular, its chunk shape `[1, H, W]` or `[1, H, W, 3]` |
| `codecs` | array of object | required | `[{"name": "imagecodecs_jpeg"}]` |
| `dimension_names` | array of string | required | `["time", "y", "x"]` or `["time", "y", "x", "c"]` |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

The values are the JPEG decoder's, whose three components are RGB by the stream's own markers: unlike
a video track's planes, a picture's color conversion is the codec's. `time` is
[`Mp4TimeArray`](#type-mp4timearray).

## 5. Source metadata

The root's and each track group's source metadata are objects with the
members below ([`Mp4Root`](#type-mp4root), [`Mp4VideoTrack`](#type-mp4videotrack),
[`Mp4JpegTrack`](#type-mp4jpegtrack), [`Mp4AudioTrack`](#type-mp4audiotrack)), in that order, translated by
[§11](#11-source-metadata-as-json). Everything
else the file holds is in its bytes, which the hierarchy references at `refkv_source/file`
([§12](#12-the-sources-bytes)). A **four-character
code** (a brand, a handler, a sample entry's type) is written as text: a string of its 4 bytes,
each the character whose code point is its value (ISO 8859-1), whatever the bytes are, rather
than a text value of [§11](#11-source-metadata-as-json), which would tag bytes that are not UTF-8.

### 5.1 The root

<a id="type-mp4root"></a>**`Mp4Root`**, the root's source metadata:

| member | type | presence | value |
|---|---|---|---|
| `brand` | [`Mp4Brand`](#type-mp4brand) | optional | when the file has an `ftyp` box of at most 4096 bytes (the first, [§8.1](#81-boxes)); absent otherwise |
| `timescale` | integer | required | the `mvhd` box's |
| `duration` | [`Integer`](#type-integer) | required | the `mvhd` box's |
| `tracks` | array of [`Mp4TrackListing`](#type-mp4tracklisting) | required | one object per track, in the order of the `trak` boxes |

<a id="type-mp4brand"></a>**`Mp4Brand`**, the `ftyp` box's brands, each brand a
four-character code:

| member | type | presence | value |
|---|---|---|---|
| `major` | string | required | `B`, its major brand |
| `minor` | integer | required | its minor version |
| `compatible` | array of string | required | its compatible brands, in order |

<a id="type-mp4tracklisting"></a>**`Mp4TrackListing`**, a track:

| member | type | presence | value |
|---|---|---|---|
| `id` | integer | required | its ID |
| `handler` | string | required | `H`, its handler |
| `codec` | string | required | `E`, its sample entry's type (`""` without one) |
| `path` | string or null | required | `P`, its group's path when the profile zarrifies it; else null |
| `reason` | string or null | required | `R`, null when the profile zarrifies it; else why not ([spec/zarrify.md §8.2](#82-tracks)) |

### 5.2 The tracks

A track's group has, as its source metadata, an [`Mp4VideoTrack`](#type-mp4videotrack) for a
video track and an [`Mp4AudioTrack`](#type-mp4audiotrack) for an audio track. Their members
are the same up to `frames` and at the end, `chunk_frames`.

<a id="type-mp4videotrack"></a>**`Mp4VideoTrack`**:

| member | type | presence | value |
|---|---|---|---|
| `id` | integer | required | its ID |
| `handler` | string | required | its handler |
| `codec` | string | required | its sample entry's type |
| `format` | string | required | `"h264"` or `"hevc"` |
| `timescale` | integer | required | the media's timescale |
| `duration` | [`Integer`](#type-integer) | required | the media's duration: its `mdhd` box's, or, when the decode time past its last fragment's sample is greater, that |
| `edits` | array of [`Mp4Edit`](#type-mp4edit) | required | its `elst` box's entries |
| `frames` | integer | required | its sample count `N` |
| `width` | integer | required | `W` ([§4.1](#41-video-tracks)) |
| `height` | integer | required | `H` |
| `chroma` | string | required | the chroma planes' subsampling: `"4:2:0"` or `"4:2:2"`, or `"4:0:0"` for pictures of no chroma planes |
| `bit_depth` | integer | required | `D`: 8, 10 or 12 |
| `profile` | integer | required | the SPS's `profile_idc` (H.264) or `general_profile_idc` (HEVC: 1 Main, 2 Main 10, 4 range extensions), the `av1C` box's `seq_profile` or the `vpcC` box's `profile` |
| `level` | integer | required | the SPS's `level_idc` (H.264) or `general_level_idc` (HEVC: 30 times the level), the `av1C` box's `seq_level_idx_0` or the `vpcC` box's `level` |
| `sync_samples` | integer | required | the count of its sync samples |
| `chunk_frames` | integer | required | the most frames a chunk holds: `F` |

<a id="type-mp4jpegtrack"></a>**`Mp4JpegTrack`**:

| member | type | presence | value |
|---|---|---|---|
| `id` | integer | required | its ID |
| `handler` | string | required | its handler |
| `codec` | string | required | its sample entry's type |
| `format` | string | required | `"mjpeg"` |
| `timescale` | integer | required | the media's timescale |
| `duration` | [`Integer`](#type-integer) | required | the media's duration, as an [`Mp4VideoTrack`](#type-mp4videotrack)'s |
| `edits` | array of [`Mp4Edit`](#type-mp4edit) | required | its `elst` box's entries |
| `frames` | integer | required | its sample count `N` |
| `width` | integer | required | `W` ([§4.3](#43-motion-jpeg-tracks)) |
| `height` | integer | required | `H` |
| `channels` | integer | required | `C`: 1 or 3 |
| `chunk_frames` | integer | required | the most frames a chunk holds: 1 |

<a id="type-mp4audiotrack"></a>**`Mp4AudioTrack`**:

| member | type | presence | value |
|---|---|---|---|
| `id` | integer | required | its ID |
| `handler` | string | required | its handler |
| `codec` | string | required | its sample entry's type |
| `format` | string | required | `"aac"`, `"mp3"` or `"pcm"` |
| `timescale` | integer | required | the media's timescale |
| `duration` | [`Integer`](#type-integer) | required | the media's duration, as an [`Mp4VideoTrack`](#type-mp4videotrack)'s |
| `edits` | array of [`Mp4Edit`](#type-mp4edit) | required | its `elst` box's entries |
| `frames` | integer | required | `N`: its sample count, or a PCM track's frames ([§4.2](#42-audio-tracks)) |
| `sample_rate` | integer | required | its sample rate ([§8.2](#82-tracks)) |
| `channels` | integer | required | its channel count `C` |
| `samples_per_frame` | integer | required | `S` |
| `samples` | integer | required | `N × S` |
| `chunk_frames` | integer | required | the most frames a chunk holds: 256, or `P` for PCM |

<a id="type-mp4edit"></a>**`Mp4Edit`**, an `elst` box's entry:

| member | type | presence | value |
|---|---|---|---|
| `duration` | [`Integer`](#type-integer) | required | its segment duration |
| `media_time` | [`Integer`](#type-integer) | required | its media time |
| `rate` | number | required | the media rate and fraction as one number |

## 6. Example

A 3-second MP4 at `https://example.org/clip.mp4` (the fixture
`formats/mp4/fixtures/mp4_h264_aac.mp4`) holds an H.264 track of 30 pictures of 64 ×
48, B-frames in groups of 10, and an AAC-LC mono track at 16 kHz. Its root's
`refkv_zarrified` is:

```json
{
  "profile": "mp4",
  "version": 0,
  "source": {"url": "https://example.org/clip.mp4", "size": 20107},
  "mp4": {
    "brand": {"major": "isom", "minor": 512, "compatible": ["isom", "iso2", "avc1", "mp41"]},
    "timescale": 16000,
    "duration": 48000,
    "tracks": [
      {"id": 1, "handler": "vide", "codec": "avc1", "path": "tracks/1", "reason": null},
      {"id": 2, "handler": "soun", "codec": "mp4a", "path": "tracks/2", "reason": null}
    ]
  }
}
```

and `tracks/1`'s `{"mp4": V}`, `V`:

```json
{"id": 1, "handler": "vide", "codec": "avc1", "format": "h264", "timescale": 10240, "duration": 30720,
 "edits": [{"duration": 48000, "media_time": 2048, "rate": 1.0}], "frames": 30, "width": 64, "height": 48,
 "bit_depth": 8, "profile": 100, "level": 10, "sync_samples": 3, "chunk_frames": 256}
```

The edit list starts the movie at media time 2048, two pictures' worth:
the B-frames' composition delay. `tracks/1/y` has the shape `[30, 48, 64]`,
the chunk shape `[30, 48, 64]` (every picture in one chunk, since 30 is at
most `F`, 256) and the codecs `[{"name": "refkv.stream", "configuration":
{"format": "h264", "setup": "AWQACv/hABhn...", "plane": "y"}}]`; its one chunk, `tracks/1/y/c/0/0/0`, is a literal header and the
30 samples' ranges, each sample's position its presentation index.
`tracks/2/samples` has the shape `[49152, 1]` (48 frames of 1024 samples),
`float32`, the codecs `[{"name": "refkv.stream", "configuration": {"format":
"aac", "setup": "FAhW5QA="}}]`.

## 7. What the layout does not express

This section is informative.

- **The movie's timeline.** The edit list maps the media timeline onto the
  movie's: it delays a track, cuts its priming, or plays part of it again.
  The layout holds the media timeline and records the edit list, so a
  reader aligning two tracks applies it.
- **Color.** The planes are the decoder's Y, U and V samples. Their color
  primaries, transfer function, matrix and range (the SPS's VUI, a `colr`
  box) are in the file; converting to RGB is the reader's. So is an HDR
  stream's transfer function: an iPhone's HDR video is 10-bit HEVC with
  HLG's, and its Dolby Vision metadata (a `dvcC` or `dvvC` box, and RPU NAL
  units in the samples, which an HEVC decoder ignores) is in the file,
  not applied: the planes are the HLG base layer's.
- **Orientation.** The `tkhd` box's matrix, which turns a phone's portrait
  video upright on the movie's display, is in the file, not applied: the
  planes are as coded.
- **Other tracks and codecs.** AV1 of the Professional and High profiles, Motion JPEG B, Dolby Vision's
  own sample entries (`dvh1`, `dvhe`), 4:2:2 H.264, 4:4:4 H.264, HEVC and VP9,
  24-bit PCM, which `bytes` has no data type for, other audio codecs, timecode, text, chapter and metadata tracks are
  recorded in `tracks` with the reason the profile does not zarrify them,
  and left in the file.
- **Metadata.** `udta` and `meta` boxes (titles, iTunes tags, GPS) are
  left in the file, not read.

# Part 2. The profile

The MP4 profile of [spec/zarrify.md](../../spec/zarrify.md) is [§8](#8-mp4-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles). The profile also says which
tracks are zarrified.

## 8. MP4 profile

### 8.1 Boxes

The input is an MP4 or QuickTime file, fragmented or not, which its **signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/mp4/profile.json](../../formats/mp4/profile.json), before MRC's) chose: bytes 0–3 of `H` are a
32-bit big-endian size of at least 8, or 1, and bytes 4–7 are `ftyp`, `moov`,
`mdat`, `wide`, `free` or `skip`. A zarrifier reads the
top-level boxes' headers, then the whole `moov` box and each whole `moof` box (and the `ftyp`
box). It does not read the media data, though a read for a box's header may run into it (from the
first read and, once the file has shown a `moof` box, 4 KiB from each box whose header is not yet
read, which holds most `moof` boxes and the `mdat` header after them, so that a fragment takes one
read), but for a Motion JPEG track's first sample, up to its frame header ([§8.2](#82-tracks)):
no other sample is read, so that the others' are taken to be the same. A read of more than 1 MiB of
that sample refuses the input, the budget `mp4.jpeg_head`, which a caller raises
([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)) (`budget: track 1's first sample has no
JPEG frame header in its first 1048576 bytes (limit "mp4.jpeg_head")`, the limit in force).

**Checks.** A zarrifier MUST reject the input unless all of these hold. They are checked
as the boxes are met, the top-level boxes first, in the file's order, then
the `moov` box's tree, then each track's samples; a rejection gives the first
that fails.

- **Size:** the file is at least 8 bytes.
- **Boxes:** every box, top-level and in a container or a sample entry, is
  at least its header's length, and ends within its parent (the file, for a
  top-level box). Bytes after the last box of a container or a sample entry
  that are too few for a box header (fewer than 8) are its `rest`; at the
  top level they are a gap.
- **Brands:** every top-level `ftyp` box's payload, after its header of 8
  or 16 bytes, holds its 8 bytes of fields ([§2](#2-boxes)): a 20-byte
  `ftyp` box with a 64-bit size is rejected with `the ftyp box at 0 has 4
  bytes, too few for its 8 bytes of fields`. The first `ftyp` box of at
  most 4096 bytes is read, for its fields, its brands and `brand`
  ([§5.1](#51-the-root)); any other is opaque.
- **Fragments' size:** the file's `moof` boxes together are at most 64 MiB, the budget
  `mp4.max_moov`, which a caller raises
  ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): past it, the input is rejected
  with `budget: the moof boxes are 67108865 bytes in all, more than 67108864 bytes (limit
  "mp4.max_moov")`, which states the limit in force (the caller's, else 2^26).
- **One movie:** the file has exactly one `moov` box, of at most 64 MiB, the same budget
  (`budget: the 67108865-byte moov box is larger than 67108864 bytes (limit "mp4.max_moov")`).
- **Tables:** in every `stsd`, `stsz`, `elst`, `stts`, `ctts`, `stsc`,
  `stco`, `co64`, `stss`, `trex`, `tfhd`, `tfdt` and `trun` box, the fields fit in the payload, and
  the table's `n` entries in the bytes after them. (An `mvhd`, `tkhd`, `mdhd` or
  `hdlr` box too short for its fields is opaque instead.)
- **Track fragments:** in the file's order, every `traf` box has a `tfhd` box, whose
  track ID is a track's of the `moov` box with a `trex` box; and every `trun` box's data starts
  within the file (from its start to its end).
- **Samples:** for every track: at most 2^24 samples, with its track fragments' (the budget
  `mp4.max_samples`, which a caller raises,
  [spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits): `budget: track 1 has 16777217
  samples, more than 16777216 (limit "mp4.max_samples")`, the limit in force), but for a PCM track of one sample size,
  which has an element a chunk of its table and a `trun` box with no table
  ([formats/mp4/source-model.md](source-model.md)); and for one with an `stsz` box: its
  `stts` box, its `ctts` box (when it has one) and its sample-to-chunk
  layout count as many samples as its `stsz` box; its `stsc` table is not
  empty (when it has samples), starts at chunk 1, its `first_chunk`s
  increase and are at most the chunk count, and no entry has 0 samples per
  chunk; and every sample ends within the file.
- **A track:** the profile zarrifies at least one track ([§8.2](#82-tracks)). This check is
  an output's (of this convention): refkv's convention makes it of the description, after the
  parser's checks ([§8.5](#85-the-description)), and the parser reads such a file. Without one, the input is
  rejected with each track's reason: `no track can
  be zarrified: track 1 (hvc1): HEVC with chroma format 3 and bit depth 8 is
  not supported: only 4:0:0, 4:2:0 or 4:2:2 of 8, 10 or 12 bits is`.

A box that is not well formed but within a box the profile does not parse
is not checked: its payload is opaque.

### 8.2 Tracks

A track is zarrified unless one of these holds, checked in this order;
the first that holds is its **reason** ([the convention §5.1](#51-the-root)),
and the track has no group:

- its handler is neither `vide` nor `soun` (`a text track`);
- its sample sizes are in an `stz2` box;
- it has no samples;
- its `stsd` box has more than one sample entry, or an `stsc` entry or a track fragment
  (its `tfhd` box's `sample_description_index`, or by default its `trex` box's) names
  another;
- its media timescale is 0;
- **video:** its sample entry is none of `avc1`, `hvc1`, `hev1`, `av01` and `vp09`; or, for
  `avc1`, its `avcC` box is absent, holds no SPS, or an SPS the profile
  cannot read, or the SPS is not 4:2:0 of 8 or 10 bits (`chroma_format_idc` 1 and both
  bit depths 8 or both 10; profiles below High are 8-bit 4:2:0); or, for `av01`, its `av1C` box is
  absent or cannot be read, or is not 4:2:0 of 8 or 10 bits (AV1's Main profile); or, for `vp09`,
  its `vpcC` box is absent or cannot be read, or is not 4:2:0 or 4:2:2 of 8, 10 or 12 bits; or, for
  `hvc1` and `hev1`, its
  `hvcC` box is absent, does not hold a VPS, an SPS and a PPS, gives NAL unit
  lengths of 3 bytes (`lengthSizeMinusOne` 2, which ISO/IEC 14496-15 does not
  allow), or its first SPS cannot be read to its bit depths (ITU-T H.265
  §7.3.2.2), or the SPS is not 4:0:0, 4:2:0 or 4:2:2 of 8, 10 or 12 bits (`chroma_format_idc` 0, 1 or 2 and
  both bit depths 8, both 10 or both 12, or for 0 the luma bit depth alone: Main, Main 10 and range extensions); or its width or
  height is 0; or its `stts` box and track fragments do not give each of its samples a time (a
  description with no `pts`, [§8.5](#85-the-description)); or its first sample is not a sync
  sample; or its sync samples do not increase, or one is past its last
  sample; or two samples share a presentation time; or a
  sample before a sync sample in decode order is presented after it; or a
  sample after a sync sample in decode order is presented before the sync
  sample before it. So a sample after a sync sample in decode order may be
  presented before it (a **leading picture**), but after the sync sample
  before: a camera's B-frames after each IDR picture are, and an open
  group's, which may reference the group before ([§8.3](#83-chunks));
- **Motion JPEG:** its sample entry is `jpeg`, `mjpa`, `dmb1`, or `mp4v` with an `esds` box of object
  type indication 0x6C; and its first sample has no JPEG frame header ([§8.1](#81-boxes)); or its
  width or height is 0; or the frame header (ITU T.81 §B.2.2) is not baseline, extended sequential or
  progressive of 8 bits (marker 0xC0 to 0xC2); or has other than 1 or 3 components; or its size is
  not the sample entry's, as an interlaced picture's fields are, a JPEG stream each; or its `stts`
  box and track fragments do not give each of its samples a time; or two samples share a
  presentation time. `mjpb` (Motion JPEG B, whose streams have no markers) and any other `mp4v`
  are other video codecs;
- **audio:** its sample entry is a QuickTime sound description of version 2, unless of
  type `lpcm`; or it is none of `mp4a`, `.mp3` and the PCM entries below; or, for a PCM entry, the
  table below refuses it, or a sample is not a whole number of frames in bytes (but for
  an `stsz` box's one sample size of 1, QuickTime's for one frame of any size);
  or its sample rate (the sample entry's, or the media timescale when that is 0, as a sample
  entry's 16 bits may have to be) or channel count is 0; or, for `mp4a`, its `esds` box (or the
  one in its `wave` box) is absent or cannot be read, or its object type
  indication is neither AAC (0x40, 0x66 to 0x68) nor MPEG audio (0x69, 0x6B);
  or, for AAC, its AudioSpecificConfig cannot be read, or its object type is
  not AAC-LC (2), alone or under SBR's and parametric stereo's (HE-AAC, explicitly 5 and 29, or
  backward-compatibly by the sync words 0x2B7 and 0x548, ISO/IEC 14496-3 §1.6.5), or its frames are
  960 samples; or its SBR's sample rate is not twice the core's; or its sample rate or
  channel count is 0;
- its track ID is an earlier zarrified track's (`its track ID n is an earlier zarrified
  track's`): a zarrified track's group is named by its ID, so of the tracks that share one,
  only the first that no other reason keeps from being zarrified is zarrified.

A video track whose two sync samples (or the last one and the end) are more than 1024 samples apart,
where every other check above passes (the groups of pictures' are its last) and no earlier zarrified
track has its ID, refuses the input: the
budget `mp4.max_group`, which a caller raises ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits))
(`budget: a group of pictures of 1025 samples, more than 1024 (limit "mp4.max_group")`, the limit in
force), as a chunk decodes from the sync sample of the group it starts in ([§8.3](#83-chunks)).

**HEVC's random access pictures.** ISO/IEC 14496-15 marks an HEVC sample as a
sync sample when its picture is an IRAP picture: an IDR, a CRA or a BLA
picture. An IRAP picture may be followed in decode order by leading pictures:
RADL pictures, which are predicted from it alone, and RASL pictures, which
may also reference the group before (a CRA picture's in an open group, as
x265 codes by default). The profile reads no sample, so it does not see which
kind an IRAP or a leading picture is; the presentation-order rules above
place them as they place H.264's, and a chunk that holds a leading picture
decodes from the sync sample before its own ([§8.3](#83-chunks)), which
decodes a RASL picture as a decoder of the whole stream does, and a RADL
picture too (its reference pictures, from the IRAP picture on, are all
decoded). A chunk that starts with a CRA picture decodes from it, and the
decoder skips that picture's RASL pictures, which are the chunk before's. A
BLA picture's RASL pictures are output by no decoder, in a chunk or in the
whole stream, so their rows are the fill value. An `hev1` track may carry
parameter sets in its samples as well as in its `hvcC` box: a chunk decodes
with the box's and with those of the samples it decodes, so a sync sample
that needs a parameter set only an earlier sample carries is decoded
wrongly, which the profile, reading no sample, does not check.

**PCM.** A PCM sample entry stores its samples in this data type, interleaved by channel, and this
byte order, by its sample size in bits (`B`, the sample entry's `sample_size`; for `ipcm` and `fpcm`,
the `PCM_sample_size` of its `pcmC` box, ISO/IEC 23003-5; for `lpcm`, its `const_bits_per_channel`):

| sample entry | `B` | data type | byte order |
|---|---|---|---|
| `sowt` | 16 | `int16` | little |
| `sowt`, `twos` | 8 | `int8` | 1 byte |
| `twos` | 16 | `int16` | big |
| `raw `, `NONE` | 8 | `uint8` | 1 byte |
| `in32`, `fl32`, `fl64` | | `int32`, `float32`, `float64` | big, unless a child box `enda` (in `wave`, or in the entry itself) holds 1 |
| `ipcm` | 8, 16 or 32 | `int8`, `int16` or `int32` | by the `pcmC` box's `format_flags`: little when its bit 0 is set |
| `fpcm` | 32 or 64 | `float32` or `float64` | by the same |
| `lpcm` (version 2) | 8, 16 or 32; 32 or 64 with the float flag (0x1) | by its `format_specific_flags`: `float32`, `float64`, or with its signed flag (0x4) `int8`, `int16` or `int32`, without it `uint8` for 8 | big with the flag 0x2 |

Any other `B`, among them 24 bits (`in24` too), is refused with `24-bit PCM is not supported: the
bytes codec has no data type for it`; so is an `lpcm` entry whose channels are not interleaved (the
flag 0x20) or whose `const_bytes_per_audio_packet` is not a frame's bytes, and an `ipcm` or
`fpcm` entry without a `pcmC` box. A version 2 entry's channel count and sample rate are its own fields'.

The channel count and sample rate of an AAC track are its
AudioSpecificConfig's (the sample entry's channel count when its channel
configuration is 0): of HE-AAC, SBR's sample rate, and of HE-AAC v2, 2 channels from its mono
core; those of an MP3 track its sample entry's.

The presentation-order rules bound the samples a chunk decodes
([§8.3](#83-chunks)). Its pictures are decoded at or after the last sync
sample presented at or before its first picture, since a sample decoded
before a sync sample is presented before it. And it decodes from the last
sync sample at or before its first picture in decode order or from the sync
sample before that, never further back, since the earlier sync sample's
leading pictures are decoded before the later one and so are not in the
chunk. With the spacing rule, a chunk decodes fewer than 2048 samples before
its first picture in decode order, so its reference fits in a payload
([§1.2](../../spec/zarrify.md#12-input)).

### 8.3 Chunks

Every chunk of every array of a zarrified track is present. A chunk of a plane or of
`samples` is the `refkv.stream` chunk ([§13](#13-coded-streams))
of these samples, in decode order, a range per run of samples that follow
each other in the file:

- **Video**, chunk `q` of the pictures `a = a_q` to `b − 1`, `b = a_{q+1}`
  ([the convention §4.1](#41-video-tracks)): the samples from a sync sample
  `s` to the last of those pictures in decode order, where `s` is the last
  sync sample at or before the first of them in decode order, or, while
  one of them is a leading picture of `s` ([§8.2](#82-tracks)), the sync
  sample before `s`. A sample's position is its presentation index less `a`
  when that is from 0 to `b − a − 1`, else −1. So the chunk decodes the
  group of pictures it starts in from its sync sample, and every picture
  its own pictures are predicted from, an open group's leading pictures
  included; the pictures it decodes and does not hold (before `a`, or after
  `b − 1` but decoded before one of its own) are dropped. A chunk that
  starts with a sync sample decodes from it. The chunks of `u` and `v` are
  `y`'s.
- **Audio**, chunk `q` of the frames `a = q × 256` to `b − 1`: the frames
  `l` to `b − 1`, frame `j`'s position −1 when `j < a` and `(j − a) × S`
  otherwise. `l = a` for the first chunk; otherwise, for AAC, `l = a − 1`
  (the frame before the chunk, whose overlap its first frame needs), for HE-AAC
  `l = max(0, a − 64)` (SBR and parametric stereo decode only after their headers, which
  AudioToolbox's streams were measured to need up to 32 frames to reach, 64 frames being about 3
  seconds at a 22.05 kHz core; the profile, reading no sample, does not see where one is, and a chunk
  whose lead-in holds none lacks them up to the next), and for
  MP3, `l` is the greatest index at most `a − 2` such that frames `l` to
  `a − 3` hold at least 511 bytes of main data, counting each frame's size
  less 38 bytes (its header, CRC and side information are at most that), or
  0 when none does: the MP3 profile's rule
  ([zarrify/mp3.md §8.2](../mp3/spec.md#82-chunks)) with MPEG-1's reservoir and
  a bound in place of each frame's side information, which a zarrifier
  does not read.

<a id="type-mp4videochunk"></a>**`Mp4VideoChunk`**, chunk `q` of `y`, `u` and `v`, of the
pictures `a` to `b − 1`:

| part | range | presence | value |
|---|---|---|---|
| the header | literal | required | the [`StreamChunk`](#type-streamchunk) header of the samples from `s` to the last of the pictures in decode order: their count, then each one's size and its position, its presentation index less `a` when that is from 0 to `b − a − 1`, else −1 |
| the samples | source ranges `(0, offset, length)` | required | those samples, in decode order, a range per run of samples that follow each other in the file |

<a id="type-mp4jpegchunk"></a>**`Mp4JpegChunk`**, chunk `q` of `pictures`:

| part | range | presence | value |
|---|---|---|---|
| the picture | source range `(0, offset, length)` | required | the sample presented `q`th, whole |

<a id="type-mp4audiochunk"></a>**`Mp4AudioChunk`**, chunk `q` of `samples`, of the frames
`a = q × 256` to `b − 1`:

| part | range | presence | value |
|---|---|---|---|
| the header | literal | required | the [`StreamChunk`](#type-streamchunk) header of the frames `l` to `b − 1`: their count, then each one's size and its position, −1 when `j < a` and `(j − a) × S` otherwise |
| the frames | source ranges `(0, offset, length)` | required | frames `l` to `b − 1`, in order, a range per run of frames that follow each other in the file |

<a id="type-mp4pcmchunk"></a>**`Mp4PcmChunk`**, chunk `q` of `samples` of a PCM track, of the
frames `q × P` to `min(N, (q + 1) × P) − 1`:

| part | range | presence | value |
|---|---|---|---|
| the frames | source ranges `(0, offset, length)` | required | those frames' bytes, in order, a range per run of them that follow each other in the file |

<a id="type-mp4timechunk"></a>**`Mp4TimeChunk`**, chunk `k` of `time`:

| part | range | presence | value |
|---|---|---|---|
| the times | `bytes` | required | the presentation times of the pictures `k × c` to `min(N, (k + 1) × c) − 1`, `c` the chunk shape's, as the array's codecs encode them: `int64` little-endian, the last chunk padded with zeros to the chunk shape, then gzip |

The `time` array's chunks are bytes entries. The output has no data
sources: its source table is source 0 alone. The archive has no other entries than
the root's, `tracks`' and each track group's `zarr.json`, the arrays' and
their chunks, and the reference to the file's bytes, `refkv_source/file`
([§12](#12-the-sources-bytes)).

### 8.4 Summary

This section is informative. Both implementations print a one-line JSON
summary, with these members:

| member | value |
|---|---|
| `brand` | the major brand, or `null` |
| `tracks` | for each track zarrified, its `id`, `format`, `path`, `frames`, `chunkFrames` and `chunks` |
| `skipped` | for each other, its `id`, `codec` and `reason` |

### 8.5 The description

This section is not part of the convention: nothing it specifies is written in an output. The
parser returns, beside the IR, a **description** of the file: what it found of the source, for a
projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). It holds none of an output's
decisions: which tracks are zarrified and each one's reason ([§8.2](#82-tracks)), and the arrays'
data types, shapes, chunks and codecs ([§4](#4-the-layout)) are the projection's. Its JSON Schema
is [`mp4/description.json`](description.json). It is a JSON object with these members:

| member | value |
|---|---|
| `brand` | the `ftyp` box's brands, an [`Mp4Brand`](#type-mp4brand), or null without one |
| `timescale`, `duration` | the `mvhd` box's |
| `tracks` | each track, in the order of the `trak` boxes, as below |

A track has these members:

| member | value |
|---|---|
| `index` | its position among the `trak` boxes |
| `id` | its `tkhd` box's track ID |
| `handler` | its `hdlr` box's handler type, as text |
| `timescale`, `duration` | its `mdhd` box's |
| `edits` | its `elst` box's entries, each an [`Mp4Edit`](#type-mp4edit) |
| `samples` | its samples: its tables', then its track fragments' ([§3](#3-tracks-and-samples)) |
| `sizes` | its samples' distinct sizes, in bytes, in the order each first appears |
| `bytes` | its samples' bytes |
| `stz2` | whether its sample sizes are in an `stz2` box |
| `stsz_sample_size` | its `stsz` box's `sample_size`, or null when the box has none or gives each sample's |
| `sample_descriptions` | its `stsd` box's entry count |
| `entries` | the sample entries the profile read |
| `other_description` | whether an `stsc` entry or a track fragment names a sample description other than the first |
| `entry` | its first sample entry, as below, or null without one |
| `pts` | of a `vide` track, or one whose sample entry is a Motion JPEG one ([§8.2](#82-tracks)), each sample's presentation time in its timescale, in decode order (its `stts` and `ctts` boxes', then its fragments'), when its `stts` box and fragments count its samples; else null |
| `sync` | of a track that has `pts`, its sync samples' indexes in decode order, from 0 (every sample when it has no `stss` box); else null |
| `elements` | the ids of IR elements ([formats/mp4/source-model.md](source-model.md)) by name: `trak`, its `trak` box, which keys a `vide` or `soun` track's stored arrays ([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)), and `first`, its first sample's `data` element, which the others follow, or null without samples |

and a sample entry these:

| member | value |
|---|---|
| `type` | its type, as text: `avc1`, `mp4a`, `sowt` and so on |
| `width`, `height` | a visual sample entry's, else 0 |
| `channels`, `sample_rate`, `sample_size`, `sound_version` | an audio sample entry's `channel_count`, sample rate (a version 2 QuickTime sound description's `audio_sample_rate`), `sample_size` (its `const_bits_per_channel`) and version, else 0 |
| `lpcm_flags`, `lpcm_packet` | a version 2 QuickTime sound description's `format_specific_flags` and `const_bytes_per_audio_packet`, else 0 |
| `video_config` | the configuration box its type names, `avcC` of `avc1`, `hvcC` of `hvc1` and `hev1`, `av1C` of `av01` and `vpcC` of `vp09`: `box`, its type; `data`, its payload in base64; and `fields`, what the profile reads of it (`profile`, `level`, `chroma`, the `chroma_format_idc`, and `luma_bits` and `chroma_bits`, the bit depths), or null when it cannot; null for another type, or without the box |
| `esds` | its `esds` box's decoder configuration (in a QuickTime `wave` box or not): `object_type_indication`, `config`, the decoder specific information in base64, and `aac`, the AudioSpecificConfig's `object_type`, `sample_rate`, `channels`, `short_frames` (960-sample frames), `sbr_sample_rate` (null without SBR) and `parametric_stereo`, or null when it cannot be read; `object_type_indication`, `config` and `aac` each null when the box cannot be read; null without one |
| `pcmC` | its `pcmC` box's `format_flags` and `sample_size`, or null |
| `enda` | its `enda` box's flag, `true` for little-endian, or null |
| `jpeg` | of a Motion JPEG sample entry, its track's first sample's JPEG frame header (ITU T.81 §B.2.2): `marker`, `precision`, `width`, `height` and `components`, or null |

The projection reads the root's and each track's source metadata ([§5](#5-source-metadata)) from
the description, and makes **refkv's plan** of the file from the description alone: `tracks`, each
track's `reason` ([§8.2](#82-tracks)), null for a track it zarrifies, and of such a track its
`format`, its samples' `geometry` (the arrays' data type among it) and what its arrays read
(`setup`, `profile`, `level` and `bit_depth` of a video track, `sample_rate`, `channels` and `spf`
of an audio one, `endian`, `bytes` and `frames` of a PCM one); and `chunk_frames`, the most frames
of a chunk ([§8.3](#83-chunks)). It rejects the file, with the check **A track** of
[§8.1](#81-boxes) and each track's reason of [§8.2](#82-tracks), when no track is zarrified. The plan belongs to refkv's convention, not to the IR.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 9. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in this
convention, each track's group ([§1](#1-declaration)). A node that declares it has, in its
attributes, the members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on a track's group |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "mp4", "version": N, "source": {"url": "<U>", "size": Z}, "mp4": S}
```

and on any other node `{"mp4": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§5](#5-source-metadata) specifies: what the file's
boxes hold for that node, translated by [§11](#11-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"mp4"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"mp4"` | [`Mp4Root`](#type-mp4root) | required | `S`, the root's source metadata ([§5.1](#51-the-root)) |

<a id="type-nodeproperty"></a>**`NodeProperty`**, a track's group's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"mp4"` | [`Mp4VideoTrack`](#type-mp4videotrack), [`Mp4JpegTrack`](#type-mp4jpegtrack) or [`Mp4AudioTrack`](#type-mp4audiotrack) | required | `S`, the track's source metadata ([§5.2](#52-the-tracks)) |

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
| `zarr_conventions` | [`Declaration`](#type-declaration) | the nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 10. Arrays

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

with no other members, and the values [§4](#4-the-layout) gives (a `chunk_grid` of the
`rectilinear` grid where [§4.1](#41-video-tracks) and [§4.2](#42-audio-tracks) say so). Chunk keys
are `<array path>/c/<i0>/<i1>/...`. A chunk whose data the file does not contain has no entry (it
reads as the fill value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, which this convention gives ([§4](#4-the-layout)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis, or, for a video track's planes whose chunks differ in length and a PCM track's samples whose last chunk is shorter, the zarr-extensions `rectilinear` grid [§4.1](#41-video-tracks) and [§4.2](#42-audio-tracks) give |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | `0` |
| `codecs` | array of object | required | the codecs below |
| `dimension_names` | array of string | required | the axes' names, in order: this convention's own ([§4](#4-the-layout)) |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | a [`Declaration`](#type-declaration) on the root and on a track's group ([§9](#9-attributes)); `{}` on `tracks` |

This document names its arrays' types after this one, by the members it gives (`shape`,
`data_type`, `chunk_grid`, `codecs`, `dimension_names` and `attributes`):
[`Mp4PlaneArray`](#type-mp4planearray), [`Mp4TimeArray`](#type-mp4timearray),
[`Mp4AudioArray`](#type-mp4audioarray), [`Mp4PcmArray`](#type-mp4pcmarray) and
[`Mp4JpegArray`](#type-mp4jpegarray); the members it does not name are as here.

**Codecs.** `codecs` is, by the array:

| array | codecs |
|---|---|
| a video track's planes, an AAC or MP3 track's `samples` | the codec `refkv.stream` of [§13](#13-coded-streams) |
| a Motion JPEG track's `pictures` | `{"name": "imagecodecs_jpeg"}`: JPEG, one complete JPEG stream per chunk, ISO/IEC 10918-1 with the JFIF/Adobe color conventions, decoding to the chunk's picture, each chunk one picture along a first dimension of 1 |
| a track's `time` | `{"name": "bytes", "configuration": {"endian": "little"}}`, then `{"name": "gzip", "configuration": {"level": 6}}` |
| a PCM track's `samples` | `{"name": "bytes"}` (no `configuration`) for a 1-byte data type, and `{"name": "bytes", "configuration": {"endian": E}}`, `E` `"little"` or `"big"`, for a larger one |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own, imagecodecs-zarr's, or refkv's own, which are named `refkv.<codec>`:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `gzip` | zarr-python | zarr-python |  |
| `imagecodecs_jpeg` | imagecodecs-zarr | imagecodecs-zarr |  |
| `refkv.stream` | refkv | refkv | [§13](#13-coded-streams) |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says: none decodes a run of frames after their lead-in ([§13](#13-coded-streams)). refkv's Python
package provides its own codecs to zarr-python through the `zarr.codecs` entry points, and the
`images` extra installs imagecodecs-zarr.

## 11. Source metadata as JSON

[§5](#5-source-metadata) lists, for each node, the file's fields and how each becomes a member of
`S`. Unless it says otherwise:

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
  `{"latin1": "é"}`), so the bytes can always be recovered. A four-character code is not a text
  value but a string of its bytes, as [§5](#5-source-metadata) says.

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
specification. An MP4 source is a file ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): the entry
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
below it would reject the input; this convention presents none there, its nodes other than the root
being under `tracks` ([§4](#4-the-layout)).

## 13. Coded streams

Audio and video formats code each frame (an MP3 or AAC frame, an H.264, HEVC, AV1 or VP9 picture)
into a run of bytes that a decoder can only decode after the frames it depends on: an MP3 frame's
bit reservoir reaches into the frames before it, an AAC frame overlaps the one before it, and an
H.264 or HEVC picture is predicted from other pictures, back to the last keyframe. A chunk of such a
stream's samples therefore holds the frames it decodes to and the frames before them that a decoder
must decode first, its **lead-in**. The array-to-bytes codec `refkv.stream` decodes such a chunk.

**The codec.** `{"name": "refkv.stream", "configuration": C}`, where `C` is a
<a id="type-streamconfiguration"></a>**`StreamConfiguration`**:

| member | type | presence | value |
|---|---|---|---|
| `format` | string | required | the coding of the frames: `"mp3"` (MPEG-1, 2 or 2.5 Layer III frames), `"aac"` (raw AAC frames, without ADTS headers), `"h264"` (H.264 access units as an MP4 file holds them: each NAL unit preceded by its length, in the length's size the setup gives), `"hevc"` (HEVC access units, the same way), `"av1"` (AV1 temporal units as an MP4 file holds them: OBUs with their sizes) or `"vp9"` (VP9 frames or superframes) |
| `setup` | string | optional | when the format has one: the decoder's configuration, base64 ([RFC 4648 §4](https://www.rfc-editor.org/rfc/rfc4648#section-4)): for `"aac"` the AudioSpecificConfig (ISO/IEC 14496-3 §1.6.2.1), HE-AAC's and HE-AAC v2's with it, for `"h264"` the AVCDecoderConfigurationRecord (an MP4 file's avcC box, ISO/IEC 14496-15 §5.3.3.1), which holds the parameter sets, for `"hevc"` the HEVCDecoderConfigurationRecord (an MP4 file's hvcC box, ISO/IEC 14496-15 §8.3.3.1), which holds the VPS, SPS and PPS and the NAL unit lengths' size (the form WebCodecs' `description` takes for both) |
| `plane` | string | optional | for `"h264"`, `"hevc"`, `"av1"` and `"vp9"` only: the plane of a decoded picture the array holds, `"y"`, `"u"` or `"v"` (`"y"` of a 4:0:0 picture, which has no other) |

There are no other members.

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
position, and a frame whose output follows the one before it (`s` samples on, or one picture on) one
or two. A header that ends inside a varint, or whose sizes do not add up to the bytes after it, is
an error.

**Decoding a chunk.** A decoder of the format, set up with `setup` and in its initial state, is
given the frames in order, one frame each time. Each frame decodes to some outputs: for audio, `s`
samples of each channel; for video, one picture. The output of frame `k` goes to the chunk's row
`position[k]` on, along the array's first axis: for audio, the `s` rows from `position[k]`,
`[s, channels]`; for video, the one row `position[k]`, `[1, height, width]` of the plane. A frame of
position −1 is decoded and its output dropped: it is the chunk's lead-in. Every row no frame fills
is the fill value: the rows past the array's end in its last chunk, and the rows of a frame the
decoder gives no output for. An output that does not fit its rows, or whose shape is not the
array's, is an error, and so is a `plane` of `"u"` or `"v"` of a stream whose pictures are 4:0:0,
which have no such plane. The outputs are the decoder's own samples, with no conversion: `float32`
for MP3 and AAC, and the planes of a 4:2:0 or 4:2:2 picture for H.264, HEVC, AV1 and VP9 (`u` and
`v` half the size of `y` along each axis, or along `x` alone for 4:2:2, rounded up), or the `y`
plane alone of a 4:0:0 HEVC picture, `uint8` for 8 bits a sample and `uint16` for 10 or 12, the
sample's value (from 0 to 2^bits − 1, not scaled to the type's range).

The outputs are placed by the frame each comes from, whatever order the decoder gives them in: an
H.264 or HEVC decoder outputs pictures in presentation order, after a delay, and may emit nothing
for a frame it cannot decode (an HEVC decoder skips the RASL pictures of the CRA picture it starts
from, and those of a BLA picture). A decoder that cannot say which frame an output comes from does
not decode this codec. Nor does one whose output for a frame depends on more than a bounded run of
the frames before it, such as ffmpeg's fixed-point MP3 decoder, which carries its rounding error
from frame to frame, so a chunk it decodes from the lead-in differs from the stream by a unit here
and there. ffmpeg's float MP3 decoder, its AAC decoder, its H.264, HEVC and VP9 decoders and
libdav1d for AV1 (the implementations' decoders, through PyAV) decode it.

**Determinism.** A chunk decodes to the same values every time, and, for MP3, H.264, HEVC, AV1 and
VP9, to the values a decoder of the whole stream gives (H.264, HEVC, AV1 and VP9 decoding is exact
by their standards). AAC's perceptual noise substitution fills a band with noise from a
pseudo-random generator whose state runs on from frame to frame, so a chunk's noise bands differ
from those of a decoder of the whole stream; every other value is the same. So does HE-AAC's SBR,
whose added noise and tones run on likewise, in every band it fills: the top half of the spectrum.
A chunk's values are its own there, of the stream's level, and the low band's are the stream's less
the error the SBR's filter banks leave (about 70 dB below a tone, measured with ffmpeg's decoder, a
lead-in of at least 32 frames reaching HE-AAC v2's parametric stereo headers).

**Producing a chunk.** This convention says which frames are a chunk's own, where each one's output
goes, and which frames before them are its lead-in ([§8.3](#83-chunks)). A zarrifier writes the
header as a literal range, then the frames as ranges of the source, a frame that starts where the
one before it ends extending that one's range. The bytes between two frames of the source are in no
range, so a decoder never sees them: one that looked for a run of frames to lock onto would drop the
frames before them, and one that reset its state would decode the frame after them from nothing.
The header holds the frames' sizes and positions, which are the source's structure, not its samples
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)).
