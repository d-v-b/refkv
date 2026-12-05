# FLAC

The Zarr layout of a FLAC file (Free Lossless Audio Codec, `.flac`,
[RFC 9639](https://www.rfc-editor.org/rfc/rfc9639)), and the translation of
its metadata blocks and tags into JSON. The rules it shares with refkv's other
conventions are stated for it in [Part 3](#part-3-the-conventions-general-rules).
How refkv produces this layout as a reference store, and which files it
accepts, is the FLAC profile, [Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `e9108d07-b24b-432f-a8ce-09d80c8073b4` ·
Schema: [schema.json](schema.json)

Changes: [changes/flac/](changes/), one file per change.

Added 2026-10-25.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

Like MP3's, the hierarchy holds decoded audio, with no OME-NGFF metadata.
The samples stay in the file as FLAC frames; the array's codecs decode them
when a chunk is read. FLAC is lossless: the array holds the recording's own
integer samples, exactly.

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§13](#13-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is in arrays ([§12](#12-source-values-as-arrays)) or on the source metadata node ([§9](#9-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), its attributes a [`Declaration`](#type-declaration) and nothing else | the root ([§4](#4-the-layout)) |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"flac"`, `version` the convention's version, `source.url` the file's URL and `source.size` its size |
| `zarr.json#/attributes/refkv_zarrified/flac` | attribute | [`FlacRoot`](#type-flacroot) | the root's source metadata ([§5.1](#51-the-root)) |
| `samples/zarr.json` | array | [`FlacArray`](#type-flacarray) | the decoded samples, a sharded array, or an unsharded one on a rectilinear grid when the frames are not of one block size ([§4.1](#41-the-array)) |
| `samples/c/<q>/0` | chunk | a [`Shard`](../../spec/zarrify.md#type-shard) of [`FlacInnerChunk`](#type-flacinnerchunk)s, or on the rectilinear grid one `FlacInnerChunk` | every shard of the array, a run of `F` frames, or on the rectilinear grid every frame ([§8.2](#82-shards)) |
| `pictures/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes `{}` | present only when some PICTURE block's data is not empty ([§4.2](#42-the-pictures)) |
| `pictures/<i>/zarr.json` | array | [`SourceArray`](#type-sourcearray), of the [bytes](#type-bytes) form | the data of the `i`-th PICTURE block, when not empty ([§4.2](#42-the-pictures)) |
| `pictures/<i>/c/<k>` | chunk | [`FlacPictureChunk`](#type-flacpicturechunk) | every chunk of a picture's array ([§8.2](#82-shards)) |
| `refkv_source/file` | object | the reference `(0, 0, Z)`, `Z` the file's size | [the source's entries](#table-source): the file's bytes, whole ([§5](#5-source-metadata)) |

| placeholder | value |
|---|---|
| `<q>` | the shard's index along `time`, in decimal, from 0 to `ceil(N / F) − 1`, or on the rectilinear grid the frame's, from 0 to `N − 1` |
| `<i>` | the index of a PICTURE block among the file's PICTURE blocks, counted from 0, in decimal |
| `<k>` | the chunk's index along `byte`, in decimal |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source
metadata of [§5.1](#51-the-root) as the member `"flac"`. Its CMO is:

```json
{
  "uuid": "e9108d07-b24b-432f-a8ce-09d80c8073b4",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/flac/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/flac/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a FLAC source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"e9108d07-b24b-432f-a8ce-09d80c8073b4"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/flac/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-flac-v<N>/formats/flac/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/flac/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-flac-v<N>/formats/flac/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a FLAC source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

There are no other members. The convention's version is in the URLs, and changes as
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**, says.

The root's attributes are `zarr_conventions` and `refkv_zarrified` and
nothing else. The arrays and the group `pictures` have no attributes.

## 2. The stream

A FLAC stream ([RFC 9639 §6](https://www.rfc-editor.org/rfc/rfc9639#section-6))
is the 4-byte **marker** `fLaC`, then **metadata blocks**, then **frames**.
All numbers are big-endian but the lengths of a Vorbis comment block, which
are little-endian.

**Metadata blocks** ([RFC 9639 §8](https://www.rfc-editor.org/rfc/rfc9639#section-8)).
Each is a 4-byte header, then its **body**: bit 7 of the header's first byte is
set on the last block, its other 7 bits are the block's **type**, and the next
3 bytes are the body's length `n`. The types:

| type | block |
|---|---|
| 0 | STREAMINFO |
| 1 | PADDING |
| 2 | APPLICATION |
| 3 | SEEKTABLE |
| 4 | VORBIS_COMMENT |
| 5 | CUESHEET |
| 6 | PICTURE |
| 7 to 126 | reserved |
| 127 | forbidden |

The first block is STREAMINFO, whose body is 34 bytes, these fields in order:

| field | size | value |
|---|---|---|
| the minimum block size | 16 bits | |
| the maximum block size | 16 bits | |
| the minimum frame size | 24 bits | 0: unknown |
| the maximum frame size | 24 bits | 0: unknown |
| the sample rate | 20 bits | |
| the channel count less 1 | 3 bits | |
| the bits per sample less 1 | 5 bits | |
| the total samples per channel | 36 bits | 0: unknown |
| the MD5 of the samples | 16 bytes | all 0: unknown |

A SEEKTABLE body is seek points of 18 bytes, each these fields:

| field | size | value |
|---|---|---|
| a sample number | 64 bits | `FFFFFFFFFFFFFFFF` for a placeholder |
| an offset | 64 bits | the offset of the frame holding it from the first frame |
| a sample count | 16 bits | that frame's sample count |

A VORBIS_COMMENT body is a vendor string and a list of fields (`NAME=value`),
each preceded by its 32-bit length, the list by its count. A CUESHEET body, a track and an
index point are these fields, in order:

| part | field | size | value |
|---|---|---|---|
| the body | a media catalog number | 128 bytes | |
| the body | the lead-in samples | 64 bits | |
| the body | a flags byte | 1 byte | bit 7: a CD |
| the body | reserved | 258 bytes | |
| the body | the track count | 1 byte | |
| the body | the tracks | | each a track |
| a track | an offset | 64 bits | |
| a track | a number | 1 byte | |
| a track | an ISRC | 12 bytes | |
| a track | a flags byte | 1 byte | bit 7: not audio; bit 6: pre-emphasis |
| a track | reserved | 13 bytes | |
| a track | the index point count | 1 byte | |
| a track | the index points | | each an index point |
| an index point | an offset | 64 bits | |
| an index point | a number | 1 byte | |
| an index point | reserved | 3 bytes | |

A PICTURE body is these fields, in order:

| field | size |
|---|---|
| the picture type | 32 bits |
| the media type's length, then the media type | 32 bits, then that many bytes |
| the description's length, then the description | 32 bits, then that many bytes |
| the width | 32 bits |
| the height | 32 bits |
| the color depth | 32 bits |
| the indexed colors | 32 bits |
| the picture data's length, then the picture data | 32 bits, then that many bytes |

An APPLICATION body is a 4-byte ID and its data.

**Frames** ([RFC 9639 §9](https://www.rfc-editor.org/rfc/rfc9639#section-9)).
A frame is a header, one subframe per channel, zero bits up to a byte
boundary, and a 16-bit CRC. The header's fields, in order:

| field | size | value |
|---|---|---|
| the sync code and the **blocking strategy** | 16 bits | `FF F8`, with the blocking strategy in bit 0 of its second byte (`F9`: a variable block size) |
| the block size code | 4 bits | below |
| the sample rate code | 4 bits | below |
| the channel assignment | 4 bits | 0 to 7 for 1 to 8 independent channels, 8 to 10 for two coded as left-side, side-right or mid-side; 11 to 15 reserved |
| the bit depth code | 3 bits | below; 3 reserved |
| a reserved bit | 1 bit | 0 |
| the **coded number** | up to 7 bytes | a frame number in a fixed block size stream (the frames before it) and a sample number in a variable one, coded as UTF-8 is but up to 7 bytes |
| the block size | 8 or 16 bits | when its code says so |
| the sample rate | 8 or 16 bits | when its code says so |
| the **CRC-8** | 8 bits | of the header's bytes before it (polynomial `x^8 + x^2 + x + 1`, initial 0) |

The codes give:

| code | gives |
|---|---|
| block size 0 | reserved |
| block size 1 | 192 |
| block size `v`, 2 to 5 | `144 × 2^v` |
| block size 6 or 7 | the 8-bit (6) or 16-bit (7) value after the number, plus 1 |
| block size `v`, 8 to 15 | `2^v` |
| sample rate 0 | STREAMINFO's |
| sample rate 12, 13 or 14 | the value after the number, in kHz (12), Hz (13) or tens of Hz (14) |
| another sample rate code | one of eleven rates |
| bit depth 0 | STREAMINFO's |
| another bit depth code | 8, 12, 16, 20, 24 or 32 |

The footer's **CRC-16** (polynomial
`x^16 + x^15 + x^2 + 1`, initial 0) covers the frame's bytes before it, so
that the CRC-16 of the whole frame is 0. A frame's header gives no length:
its subframes end where their bits do.

A frame decodes alone: unlike MP3's or AAC's, its samples depend on no other
frame. Its **block size** is the samples per channel it decodes to. A
stream is a **fixed block size stream** when its first frame's blocking
strategy bit is 0, and then every frame but the last has the same block
size, and the last may have fewer; it is a **variable block size stream**
when that bit is 1, and then the frames may hold different block sizes, and
each frame's coded number is the number of its first sample.

## 3. Tags

FLAC has no tags of its own beyond its Vorbis comments, but other tools add
MP3's: **ID3v2 tags** at the start of the file, before `fLaC`, and an **ID3v1
tag**, the last 128 bytes of the file when they start with `TAG`, measured
as [mp3.md §3](../mp3/spec.md#3-tags) says. The convention does not decode an ID3v2
tag's frames.

## 4. The layout

The hierarchy is a group at the root with an array at path `samples` and,
when the file has PICTURE blocks with data, a group `pictures` of arrays:
the root `zarr.json` is `{"zarr_format": 3, "node_type": "group",
"attributes": A}`, where `A` has `zarr_conventions` and `refkv_zarrified`
([§1](#1-declaration)) and nothing else.

### 4.1 The array

The stream's frames are numbered from 0 in file order; `N` is their count,
`B_j` frame `j`'s block size, `B = B_0` the first frame's, `C` the channel
count, `b` the bits per sample and `T` the samples per channel, the frames'
block sizes summed. The frames are **of one block size** when every frame but
the last holds `B` samples and the last at most `B`: those of every fixed
block size stream, and of a variable one whose frames do so. Then the
array is a **sharded** array ([spec/zarrify.md §2.1](../../spec/zarrify.md#21-virtual-shards)):
each frame is an **inner chunk**, and each run of `F` frames a **shard**,
one key of the store. The **inner chunk shape** is `[B, C]`: inner chunk `j` is frame `j`.
The **shard shape** is `[F, 1]` inner chunks, with **`F = min(512, N)` frames per shard**:
shard `q`, at `samples/c/<q>/0`, holds the frames `q × F` to `min(N, (q + 1) × F) − 1`. The
**inner codecs** are `[{"name": "refkv.stream", "configuration": {"format": "flac", "setup":
S}}]` (a [`StreamConfiguration`](#type-streamconfiguration)), where `S` is
the base64 of the **setup**: `fLaC`, then the 4-byte header `80 00 00 22` (the last block,
STREAMINFO, 34 bytes), then the file's STREAMINFO body
([§14](#14-coded-streams)).

Otherwise, where the frames are not of one block size, the array is
**unsharded**, on the zarr-extensions **rectilinear grid**
([chunk-grids/rectilinear](https://github.com/zarr-developers/zarr-extensions/tree/main/chunk-grids/rectilinear)),
since sharding's inner chunks are of one shape: each frame is a **chunk**,
one key of the store, chunk `j`, at `samples/c/<q>/0` with `<q>` the index `j`, frame `j`, and the
**codecs** are the inner codecs above.

<a id="type-flacarray"></a>**`FlacArray`**, the array's `zarr.json`: a
[`ShardedArray`](../../spec/zarrify.md#type-shardedarray), sharded as
[spec/zarrify.md §2.1](../../spec/zarrify.md#21-virtual-shards) says, of an unsharded array that is
otherwise [§10](#10-arrays)'s
([`ArrayDocument`](#type-arraydocument), its fill value 0), or, on the rectilinear grid, an
unsharded `ArrayDocument` of the members below; these are its members that differ from an
`ArrayDocument`'s:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[T, C]` |
| `data_type` | string | required | `"int8"` when `b ≤ 8`, `"int16"` when `b ≤ 16`, else `"int32"`: the smallest signed integer that holds a sample |
| `chunk_grid` | object | required | regular, its chunk shape the shard's, `[F × B, C]`; on the rectilinear grid exactly `{"name": "rectilinear", "configuration": {"kind": "inline", "chunk_shapes": [Λ, C]}}`, `Λ` the block sizes `B_0` to `B_(N−1)` in order, each run of `r > 1` equal ones `w` written `[w, r]`, as [mp4.md §4.1](../mp4/spec.md#41-video-tracks) writes a track's chunks |
| `codecs` | array of object | required | `[{"name": "sharding_indexed", "configuration": {"chunk_shape": [B, C], "codecs": [the inner codecs], "index_codecs": [{"name": "bytes", "configuration": {"endian": "little"}}, {"name": "crc32c"}], "index_location": "end"}}]`, its configuration a [`ShardingConfiguration`](../../spec/zarrify.md#type-shardingconfiguration); on the rectilinear grid the inner codecs |
| `dimension_names` | array of string | required | `["time", "channel"]` |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

Inner chunk `j` of the array, `[j × B, (j + 1) × B)` along `time`, is
frame `j` as a `refkv.stream` chunk of one frame
([§14](#14-coded-streams), a
[`FlacInnerChunk`](#type-flacinnerchunk)): the header `01`,
the frame's length as a varint and `02` (its position 0, less −1, as a
zigzag varint), then the frame's bytes. Its samples fill its first rows: the
last frame's, when it holds fewer than `B`, are followed by the fill value,
past the array's end. A shard is its frames' inner chunks, one after the
other, then the shard index, whose entries past the last frame (in the last
shard only) are empty ([spec/zarrify.md §2.1](../../spec/zarrify.md#21-virtual-shards), a
[`Shard`](../../spec/zarrify.md#type-shard)).

On the rectilinear grid, chunk `j`, `[T_j, T_j + B_j)` along `time`, `T_j`
the block sizes of the frames before it summed, is frame `j` as the same
`refkv.stream` chunk of one frame; its samples fill it, with no fill value.

So a reader that reads a few samples reads the shard index and the frames
that hold them, or on the rectilinear grid those frames' chunks, and nothing
else; the store holds one key per `F` frames, or on the rectilinear grid one
per frame.
Since frames decode alone, no inner chunk needs another's frames.

### 4.2 The pictures

The `pictures` group, `{"zarr_format": 3, "node_type": "group",
"attributes": {}}`, present only when some PICTURE block's data is not
empty, holds for the `i`-th PICTURE block of the file, counted from 0, whose
picture data is not empty, the array `pictures/<i>`: the data, as **bytes**
([§12](#12-source-values-as-arrays): `uint8`,
dimension `byte`; a [`SourceArray`](#type-sourcearray) of the
[bytes](#type-bytes) form). Its fields are in `pictures` of [§5.1](#51-the-root). A
picture whose media type is `-->` holds a URI, as text, in place of an image;
its array holds the URI's bytes.

### 4.3 The samples

Sample `i` of channel `c` is the `i`th sample of channel `c` that a FLAC
decoder ([RFC 9639](https://www.rfc-editor.org/rfc/rfc9639)) gives decoding the
frames one after the other: an integer of `b` bits, the recording's own, after
the stereo decorrelation is undone, as a signed integer of the array's data
type. A decoder that gives the samples in the high bits of a wider integer
(ffmpeg's: a 24-bit sample in the top 24 bits of 32) is shifted back. FLAC is
lossless, and decoding is exact: every conforming decoder gives these values,
and STREAMINFO's MD5, when it is not 0, is the MD5 of the array's samples,
interleaved, each little-endian in `ceil(b / 8)` bytes, sign-extended
([RFC 9639 §8.2](https://www.rfc-editor.org/rfc/rfc9639#section-8.2)).

The sample rate is `sample_rate` of [§5.1](#51-the-root); sample `i` is at
`i / sample_rate` seconds from the stream's start.

## 5. Source metadata

The root's source metadata `S` ([§9](#9-attributes))
is a [`FlacRoot`](#type-flacroot), an object with the members of [§5.1](#51-the-root), in that order,
translated by [§11](#11-source-metadata-as-json).
Everything the file holds is in its bytes, which the hierarchy references at
`refkv_source/file` ([§13](#13-the-sources-bytes)).

### 5.1 The root

<a id="type-flacroot"></a>**`FlacRoot`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `sample_rate` | integer | required | STREAMINFO's, which every frame has ([§8.1](#81-the-stream)) |
| `channels` | integer | required | STREAMINFO's, likewise |
| `bits_per_sample` | integer | required | STREAMINFO's, likewise |
| `block_size` | integer | required | `B` |
| `frames` | integer | required | `N` |
| `samples` | integer | required | `T`, the samples per channel |
| `duration` | number or null | required | `T / sample_rate`, in seconds, as a number; `null` when the sample rate is 0 (allowed for data that is not audio) |
| `streaminfo` | [`FlacStreaminfo`](#type-flacstreaminfo) | required | the STREAMINFO block's fields |
| `blocks` | array of [`FlacBlock`](#type-flacblock) | required | one object per metadata block, in file order |
| `seek_table` | [`FlacSeekTable`](#type-flacseektable) | optional | when the file has a SEEKTABLE block |
| `vorbis_comment` | [`FlacVorbisComment`](#type-flacvorbiscomment) | optional | when the file has a VORBIS_COMMENT block |
| `cuesheets` | array of [`FlacCuesheet`](#type-flaccuesheet) | optional | when the file has CUESHEET blocks: one object per block, in file order (RFC 9639 does not limit them to one) |
| `pictures` | array of [`FlacPicture`](#type-flacpicture) | optional | when the file has PICTURE blocks: one object per block, in file order |
| `applications` | array of [`FlacApplication`](#type-flacapplication) | optional | when the file has APPLICATION blocks: one object per block |
| `id3v2` | array of [`Mp3Id3v2`](../mp3/spec.md#type-mp3id3v2) | optional | one object per ID3v2 tag at the start, as [mp3.md §5.1](../mp3/spec.md#51-the-root) writes it; absent when there is none |
| `id3v1` | [`Mp3Id3v1`](../mp3/spec.md#type-mp3id3v1) | optional | the ID3v1 tag's fields, as [mp3.md §5.1](../mp3/spec.md#51-the-root) writes them; absent when there is none |

<a id="type-flacstreaminfo"></a>**`FlacStreaminfo`**, the STREAMINFO block's fields
([§2](#2-the-stream)):

| member | type | presence | value |
|---|---|---|---|
| `min_block_size` | integer | required | the minimum block size |
| `max_block_size` | integer | required | the maximum block size |
| `min_frame_size` | integer | required | the minimum frame size |
| `max_frame_size` | integer | required | the maximum frame size |
| `sample_rate` | integer | required | the sample rate |
| `channels` | integer | required | the channel count |
| `bits_per_sample` | integer | required | the bits per sample |
| `total_samples` | integer | required | the total samples per channel |
| `md5` | string | required | `h`, the MD5 as 32 lowercase hexadecimal digits, as `md5sum` and `metaflac --show-md5sum` print it (not base64: [§11](#11-source-metadata-as-json) allows a convention its own form) |

<a id="type-flacblock"></a>**`FlacBlock`**, a metadata block:

| member | type | presence | value |
|---|---|---|---|
| `type` | string or integer | required | its type's name (`"STREAMINFO"`, `"PADDING"`, `"APPLICATION"`, `"SEEKTABLE"`, `"VORBIS_COMMENT"`, `"CUESHEET"`, `"PICTURE"`), or its number for a reserved type |
| `size` | integer | required | its body's length |

<a id="type-flacseektable"></a>**`FlacSeekTable`**, the SEEKTABLE block's:

| member | type | presence | value |
|---|---|---|---|
| `points` | integer | required | its seek points, the placeholders not counted |
| `placeholders` | integer | required | its placeholders |

The points themselves are where the frames are, which the array's shard indexes
(or on the rectilinear grid its chunks' references) hold too: they are in the file's bytes.

<a id="type-flacvorbiscomment"></a>**`FlacVorbisComment`**, the VORBIS_COMMENT block's:

| member | type | presence | value |
|---|---|---|---|
| `vendor` | [`Text`](#type-text) | required | `V`, the vendor string, as a text value (UTF-8, or `{"latin1": ...}`) |
| `comments` | array of [`Text`](#type-text) | required | each field, in order and whole (`"TITLE=A tone"`), as text values. Names repeat, and their case differs from file to file, so the fields stay a list |

<a id="type-flaccuesheet"></a>**`FlacCuesheet`**, a CUESHEET block's:

| member | type | presence | value |
|---|---|---|---|
| `catalog` | [`Text`](#type-text) | required | the catalog number up to the first NUL, as a text value |
| `lead_in` | [`Integer`](#type-integer) | required | the lead-in samples |
| `cd` | boolean | required | the flags' bit 7: a CD |
| `tracks` | array of [`FlacCuesheetTrack`](#type-flaccuesheettrack) | required | the tracks, in order |

<a id="type-flaccuesheettrack"></a>**`FlacCuesheetTrack`**:

| member | type | presence | value |
|---|---|---|---|
| `offset` | [`Integer`](#type-integer) | required | its offset |
| `number` | integer | required | its number |
| `isrc` | [`Text`](#type-text) | required | its ISRC up to the first NUL, as a text value |
| `audio` | boolean | required | whether it is audio: its flags' bit 7 clear |
| `pre_emphasis` | boolean | required | its flags' bit 6 |
| `indexes` | array of [`FlacCuesheetIndex`](#type-flaccuesheetindex) | required | its index points, in order |

<a id="type-flaccuesheetindex"></a>**`FlacCuesheetIndex`**, an index point:

| member | type | presence | value |
|---|---|---|---|
| `offset` | [`Integer`](#type-integer) | required | its offset |
| `number` | integer | required | its number |

<a id="type-flacpicture"></a>**`FlacPicture`**, a PICTURE block's fields:

| member | type | presence | value |
|---|---|---|---|
| `type` | integer | required | the picture type |
| `media_type` | [`Text`](#type-text) | required | the media type |
| `description` | [`Text`](#type-text) | required | the description |
| `width` | integer | required | the width |
| `height` | integer | required | the height |
| `depth` | integer | required | the color depth |
| `colors` | integer | required | the indexed colors |
| `size` | integer | required | the data's length; the data is the array `pictures/<i>` ([§4.2](#42-the-pictures)), which a picture of size 0 does not have |

<a id="type-flacapplication"></a>**`FlacApplication`**, an APPLICATION block's:

| member | type | presence | value |
|---|---|---|---|
| `id` | [`Text`](#type-text) | required | its ID as text |
| `size` | integer | required | the length of its data, which the file's bytes hold |

`sample_rate` to `duration` describe the array, so that a reader need not
read STREAMINFO; the blocks' fields are there so that a reader finds the
recording's description, labels, cue points and pictures without decoding
the blocks.

## 6. Example

A mono 16-bit stream at 16 kHz of 8 frames of 1024 samples (the last 832),
with no tags and no blocks but STREAMINFO, at `https://example.org/tone.flac`
(the fixture `formats/flac/fixtures/flac_mono_16.flac`, 10209 bytes), has this root
`zarr.json`:

```json
{
  "zarr_format": 3,
  "node_type": "group",
  "attributes": {
    "zarr_conventions": [{
      "uuid": "e9108d07-b24b-432f-a8ce-09d80c8073b4",
      "schema_url": "https://d-v-b.github.io/refkv/conventions/flac/schema.json",
      "spec_url": "https://d-v-b.github.io/refkv/conventions/flac/",
      "name": "refkv_zarrified",
      "description": "The Zarr layout of a FLAC source zarrified by refkv, and the source's metadata"
    }],
    "refkv_zarrified": {
      "profile": "flac",
      "version": 0,
      "source": {"url": "https://example.org/tone.flac", "size": 10209},
      "flac": {
        "sample_rate": 16000,
        "channels": 1,
        "bits_per_sample": 16,
        "block_size": 1024,
        "frames": 8,
        "samples": 8000,
        "duration": 0.5,
        "streaminfo": {
          "min_block_size": 1024,
          "max_block_size": 1024,
          "min_frame_size": 1074,
          "max_frame_size": 1305,
          "sample_rate": 16000,
          "channels": 1,
          "bits_per_sample": 16,
          "total_samples": 8000,
          "md5": "603c633f2f9016a27b9f3a74bdf814d9"
        },
        "blocks": [{"type": "STREAMINFO", "size": 34}]
      }
    }
  }
}
```

Its array `samples/zarr.json` has the shape `[8000, 1]`, the data type
`int16`, the chunk shape `[8192, 1]` (one shard of 8 frames), and the codecs
`[{"name": "sharding_indexed", "configuration": {"chunk_shape": [1024, 1],
"codecs": [{"name": "refkv.stream", "configuration": {"format": "flac",
"setup": "ZkxhQ4AAACIEAAQAAAQyAAUZA+gA8AAAH0BgPGM/L5AWonufOnS9+BTZ"}}],
"index_codecs": [{"name": "bytes", "configuration": {"endian": "little"}},
{"name": "crc32c"}], "index_location": "end"}}]`. The one shard,
`samples/c/0/0`, is 17 ranges: for each frame a 4-byte literal header (the
first's `01 92 0A 02`: one frame, of 1298 bytes, at position 0) and the
frame's range of source 0 (the first's `(42, 1298)`, right after the
STREAMINFO block), then a 132-byte literal, the index (8 entries, the first
`(0, 1302)`) and its CRC-32C.

## 7. What the layout does not express

This section is informative.

- **Shards of frames not of one block size.** A stream whose frames are
  not of one block size has no regular grid of frames, and sharding's
  inner chunks are of one shape, so its array is unsharded, on a
  rectilinear grid ([§4.1](#41-the-array)): its store holds one key per
  frame, and a reader reads the frames' references, not a shard's index.
- **Streams of old variable block size encoders.** Flake before the
  blocking strategy bit wrote frames of different block sizes, numbered by
  sample, with the bit 0; such a stream breaks a fixed block size stream's
  numbering, and the profile rejects it ([§8.1](#81-the-stream)).
- **The channel layout.** The channels are in the order of the frames'
  channel assignment ([RFC 9639 §9.1.3](https://www.rfc-editor.org/rfc/rfc9639#section-9.1.3)),
  or as a `WAVEFORMATEXTENSIBLE_CHANNEL_MASK` Vorbis comment says; the
  convention keeps the comment and does not apply it.
- **The seek table's points**, the reserved bytes of a cue sheet and the
  frames' per-frame coding (channel decorrelation, predictors) are in the
  file's bytes, not in the root.
- **Pictures as images.** A picture is kept as its bytes, not decoded.

# Part 2. The profile

The FLAC profile of [spec/zarrify.md](../../spec/zarrify.md) is [§8](#8-flac-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 8. FLAC profile

### 8.1 The stream

The input is a FLAC file, which its **signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/flac/profile.json](../../formats/flac/profile.json)) chose: `H` holds the bytes `66 4C 61 43`
(`fLaC`) at the offset `A` after the ID3v2 tags at its start (0 without one),
each tag `ID3`, its size bytes each below `80`, measured as
[the convention §3](#3-tags) says. Its precedence, 95, is before MP3's, whose
signature also takes a file that starts with `ID3`. A FLAC file whose ID3v2
tags end past `H` (552 bytes) does not match: the MP3 profile's signature
then takes it, and that profile rejects it; naming the FLAC profile
(`FlacSource`, [spec/zarrify.md §1.7](../../spec/zarrify.md#17-named-inputs-and-layouts)) reads it.

**Reads.** A frame's header gives no length, and no index records every
frame's offset: a SEEKTABLE holds a few points, a frame in each run of
seconds, and a file need not have one. So the profile reads every frame's
bytes, as the MP3 profile does, and finds each frame's end by its CRC-16
(below). It reads in rounds, so that it holds at most 16 MiB of frames at a
time: the file's first 64 KiB and its last 128 bytes; then, while the
metadata blocks run past what it holds, the 64 KiB from each block header
it does not hold, and of each block's body what the profile decodes
(STREAMINFO, SEEKTABLE, VORBIS_COMMENT and CUESHEET whole, an APPLICATION
block's ID, a PICTURE block's fields up to its data); then the frames, 16 MiB
at a time. Bytes read per file: every frame, the metadata blocks but the
data of pictures, padding and applications past the 64 KiB windows, the
ID3v2 headers, and the last 128 bytes; in `1 + k + ceil(M / 16 MiB)` rounds
at most, `k` the block headers past the 64 KiB windows read before them and
`M` the frames' bytes. A 3-minute stereo track at 44.1 kHz, about 20 MiB of
frames after a 1 MiB cover picture, is read in 4 rounds, its picture's data
unread but the first 64 KiB.

**Checks.** A zarrifier MUST reject the input unless all of these hold, checked in this
order:

- **ID3v2 tags:** for each tag at the start, as
  [mp3.md §8.1](../mp3/spec.md#81-the-stream) checks them (its header within the
  file, syncsafe size bytes, the tag within the file), with its messages.
- **Marker:** `fLaC` at `A`, before `E`, where `E` is the file's size, or
  its size less 128 when the last 128 bytes, at or after `A`, start with
  `TAG` (the ID3v1 tag): `no fLaC marker at <A>`.
- **Metadata blocks:** from `A + 4`, each block, up to the one whose header
  has bit 7 set: its header is before `E`; its type is not 127; the first
  block is STREAMINFO, and no STREAMINFO, SEEKTABLE or VORBIS_COMMENT block
  follows one of its type; a STREAMINFO body is 34 bytes, a SEEKTABLE body a
  multiple of 18, an APPLICATION body at least 4; the block ends at or before
  `E`; STREAMINFO's bits per sample are at least 4; and a VORBIS_COMMENT,
  CUESHEET or PICTURE body is its fields exactly, no length past its end and
  no byte after its last field (`the PICTURE block at 42 is malformed: its
  fields and data do not fit its body`).
- **The first frame:** the frames start right after the last block, at
  `P0`: `P0 < E` (`no audio frames: ...`), and a valid frame header starts
  there (`the frame header at 42 is not valid: no frame sync code`; `...: a
  CRC-8 that does not match`): the sync code, no reserved or forbidden code
  ([the convention §2](#2-the-stream)), a coded number of the extended UTF-8
  form, and its CRC-8.
- **Each frame:** its blocking strategy is the first frame's (`the frame at
  180 changes the blocking strategy from fixed to variable`); its sample
  rate, channel count and bit depth, each its own or, for code 0,
  STREAMINFO's, are STREAMINFO's (`the frame at 180 changes the sample rate
  from 8000 to 16000`); its coded number is, in a fixed block size stream,
  its index, and in a variable block size stream the block sizes of the
  frames before it summed (`the frame at 180 starts at sample 1, not 64`);
  and, in a fixed block size stream, it holds no more samples than the first
  frame, and a frame that another follows holds as many as the first (`only
  the last frame may hold fewer`).
- **Each frame's end** (below) is found within 16 MiB of its start (`the
  frame at 3939 (frame 3) has no end: ...`).
- **Total:** when STREAMINFO's total samples are not 0, the frames hold
  that many samples per channel (`the frames hold 5120 samples per channel,
  not STREAMINFO's 8000`: a stream cut at a frame's end).

**Frames.** Frame 0 starts at `P0`. Frame `j`, starting at `p`, ends at the
first `q > p + h + 2` (`h` its header's length) at which the CRC-16 of the
bytes `[p, q)` is 0 and either `q = E` or a valid frame header starts at `q`;
frame `j + 1` starts at `q`, and its checks (above) require its number to be
`j + 1`, or in a variable block size stream `B_0 + … + B_j`. The last frame
is the one that ends at `E`. A frame that has no such `q` (a byte of it changed, the stream cut inside it, the next header's CRC-8
broken) rejects the input.

So a frame is found by two checks at once: a CRC-16 of 0 over the frame (the
chance that a wrong end passes it is 2^−16) and a valid header after it, its
sync code and its CRC-8 (2^−8): a sync code inside a frame's audio data,
which FLAC does not prevent, is not taken for a frame. Since the CRC-16 of a
run of whole frames is 0 at the end of each, a header numbered wrongly ends
the frame before it (and rejects the input) rather than making it run on to
the next header that matches. There are no bytes between
frames, nor after the last but the ID3v1 tag: a stream with junk there has
no last frame. The frames' bytes are read to find the frames and check their
CRCs, not decoded: the output is the frames' offsets and lengths, which are
the stream's structure ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and
a stream whose CRCs fail is rejected, as a decoder would stop.

**Why two grids.** Sharding's inner chunks are of one shape: a frame is an
inner chunk only when the frames are of one block size, every frame but the
last holding `B` samples and the last at most `B`. Chunks of whole frames on
a regular grid (the MP3 profile's layout) need that too: a chunk of `k`
frames covers `k × B` samples only when the frames hold `B` each, and a
frame across a chunk boundary would be decoded by two chunks and placed by
neither. So a stream whose frames are not of one block size, rare (libFLAC
and ffmpeg write fixed block sizes), is given the rectilinear grid, a chunk a
frame ([§4.1](#41-the-array)), and is not sharded; zarr-python reads it once
`zarr.config.set({"array.rectilinear_chunks": True})` is set, as importing
`refkv.zarr` does. A variable block size stream whose frames are of one
block size is sharded as a fixed one is: the grid follows the frames' block
sizes, not the blocking strategy.

### 8.2 Shards

Inner chunk `j` ([the convention §4.1](#41-the-array)), or on the rectilinear
grid chunk `j`, frame `j` of length `L` bytes at `o`, is the reference of two
ranges: a literal range of its
`refkv.stream` header (`01`, `varint(L)`, `02`) and the frame's range of
source 0, `(o, L)`:

<a id="type-flacinnerchunk"></a>**`FlacInnerChunk`**, inner chunk `j`, or on the rectilinear grid
chunk `j`, frame `j` of length `L` at `o`:

| part | range | presence | value |
|---|---|---|---|
| the header | literal | required | the [`StreamChunk`](#type-streamchunk) header of one frame: `01`, `varint(L)`, `02` (its position 0, less −1, as a zigzag varint) |
| the frame | source range `(0, o, L)` | required | the frame's bytes |

The array is sharded as
[spec/zarrify.md §2.1](../../spec/zarrify.md#21-virtual-shards) says, `F = min(512, N)`
inner chunks a shard: the array has `ceil(N / F)` shards, each present, and
shard `q`'s reference, a [`Shard`](../../spec/zarrify.md#type-shard) of the shard shape `[F, 1]`, is
the headers and ranges of its frames in order, then
the literal index, `16 × F + 4` bytes. No ranges are joined, with or
without checksums: a header lies between each two frames. On the rectilinear
grid the array has `N` chunks, each present, each that reference alone.

A shard's payload is at most `41 × F + 12` bytes for frames of less than
2^28 bytes at offsets below 2^49 (each frame's literal header part at most 10
bytes, its source range part at most 15 and its index entry 16, and the
index's part at most 12 bytes besides its entries): 21 004 bytes for
`F = 512`, and with checksums, each source range part up to 6 bytes longer,
24 076, within the 32 KiB that shards are sized to and the 65 519 that a
reference may hold ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)). A
reader of a few frames reads the shard's index, 8 KiB, and those frames.

The pictures' arrays ([the convention §4.2](#42-the-pictures)) are cut as
bytes are ([§12](#12-source-values-as-arrays)), each
chunk a range of source 0 (the last chunk's zero padding a literal range):

<a id="type-flacpicturechunk"></a>**`FlacPictureChunk`**, chunk `k` of the array of a picture
whose data, `d` bytes, starts at `s`, in chunks of `c` bytes, with `m = min(c, d − k × c)`:

| part | range | presence | value |
|---|---|---|---|
| the data | source range `(0, s + k × c, m)` | required | the chunk's bytes of the picture's data |
| the padding | literal | optional | when `m < c` (the last chunk): `c − m` zero bytes |

The ranges lie within the file. The output has no data sources: its source
table is source 0 alone. The archive has no other entries
than the root's, the array's and the pictures' `zarr.json`, the shards (or
on the rectilinear grid the frames' chunks), the pictures' chunks, and the
reference to the file's bytes ([§13](#13-the-sources-bytes)).

### 8.3 Summary

This section is informative. Both implementations print a one-line JSON
summary, with these members:

| member | value |
|---|---|
| `sampleRate` | the sample rate |
| `channels` | the channel count |
| `bitsPerSample` | the bits per sample |
| `blockSize` | `B` |
| `frames` | `N` |
| `samples` | `T` |
| `duration` | in seconds |
| `shardFrames` | `F`, or null on the rectilinear grid |
| `shards` | the array's shards, or null on the rectilinear grid |
| `pictures` | the PICTURE blocks |
| `tags` | those of `"id3v2"` and `"id3v1"` the file has, in that order |
| `joinRanges` | whether ranges adjacent across inner chunks would be joined: not when the zarrifier records checksums, [spec/zarrify.md §2.1](../../spec/zarrify.md#21-virtual-shards); absent on the rectilinear grid, which has no inner chunks |

### 8.4 The description

This section is not part of the convention: nothing it specifies is written in an output. The
parser returns, beside the IR, a **description** of the file: what it found of the source, for a
projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). It holds none of an output's
decisions: the frames of a shard ([§8.2](#82-shards)), and the array's data type, shape, grid,
chunks and codecs ([§4.1](#41-the-array)) are the projection's. Its JSON Schema is
[`flac/description.json`](description.json). It is a JSON object with these members:

| member | value |
|---|---|
| `streaminfo` | the STREAMINFO block's fields, a [`FlacStreaminfo`](#type-flacstreaminfo) |
| `frames` | `N`, the frames |
| `block_size` | `B`, the first frame's samples per channel, which every frame but the last has in a fixed block size stream ([§8.1](#81-the-stream)) |
| `blocking_strategy` | the frames' blocking strategy, the first frame's ([§2](#2-the-stream)): `"fixed"` or `"variable"` |
| `samples` | `T`, the frames' samples per channel |
| `blocks` | each metadata block, a [`FlacBlock`](#type-flacblock), in file order |
| `seek_table` | the SEEKTABLE block's, a [`FlacSeekTable`](#type-flacseektable), or null |
| `vorbis_comment` | the VORBIS_COMMENT block's, a [`FlacVorbisComment`](#type-flacvorbiscomment), or null |
| `cuesheets` | each CUESHEET block's, a [`FlacCuesheet`](#type-flaccuesheet), in file order |
| `pictures` | each PICTURE block's fields, a [`FlacPicture`](#type-flacpicture), in file order |
| `applications` | each APPLICATION block's, a [`FlacApplication`](#type-flacapplication), in file order |
| `id3v2` | each ID3v2 tag's header at the start, an [`Mp3Id3v2`](../mp3/spec.md#type-mp3id3v2), in order |
| `id3v1` | the ID3v1 tag's fields, an [`Mp3Id3v1`](../mp3/spec.md#type-mp3id3v1), or null |
| `elements` | the ids of IR elements ([formats/flac/source-model.md](source-model.md)) by name: `frames`, the first frame's `data` element, which the others follow; `streaminfo`, the STREAMINFO block's value, which keys the samples' stored array ([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)); `id3v1`, the ID3v1 tag's value, or null; and `pictures`, each picture's `data` value, in the order of `pictures`, null for a picture of no data |

The root's source metadata of [§5.1](#51-the-root) follows from the description: `sample_rate`,
`channels` and `bits_per_sample` from `streaminfo`, `duration` from `samples` and the sample rate,
and the root's other members ([§5.1](#51-the-root)) as the description gives them, each optional
one absent when it is null or empty (the description's `blocking_strategy` and `elements` are not
the root's); and the `refkv.stream` setup from the bytes of the `streaminfo` element ([§4.1](#41-the-array)).
The projection reads them so, and makes **refkv's plan** of the file from the description and the
samples' stored array, whose units along `time` are the frames
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)): `frames`, sharded, `F`
frames a shard ([§8.2](#82-shards)), where those units are of one block size
([§4.1](#41-the-array): of one length but the last, which is no longer), or else, where they are
not, the frames' block sizes, the rectilinear grid's ([§4.1](#41-the-array)); and, where the IR's
budget left that array no grid ([spec/stored-array.md §6](../../spec/stored-array.md#6-in-the-ir)),
sharded for a fixed block size stream, whose frames the profile checked are of one block size, and
refused, as a budget, for a variable one; and `data_type`, the array's data type, from
`bits_per_sample` ([§4.1](#41-the-array)). The plan belongs to refkv's convention, not to the IR.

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
{"profile": "flac", "version": N, "source": {"url": "<U>", "size": Z}, "flac": S}
```

`N` is the convention's version, and `S` is the root's **source metadata**, an object whose
content [§5](#5-source-metadata) specifies: what the file's metadata blocks and tags hold,
translated by [§11](#11-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"flac"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"flac"` | [`FlacRoot`](#type-flacroot) | required | `S`, the root's source metadata ([§5.1](#51-the-root)) |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the file |
| `size` | integer | required | `Z`, the file's size in bytes, after `url` ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§13](#13-the-sources-bytes)) |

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
source's metadata that grows with the data and the source's values kept as arrays
([§12](#12-source-values-as-arrays)). This convention's one kind of such values, its pictures, is
outside it, under the root's `pictures` ([§4.2](#42-the-pictures)), and it keeps nothing else
there, so the node's `zarr.json`, which exists only when it has source metadata or arrays, does not
exist. The references to the source's bytes are under it, as keys that are not nodes
([§13](#13-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where the convention places them:

| member | defined by | on |
|---|---|---|
| `zarr_conventions` | [`Declaration`](#type-declaration) | the root, which declares the convention |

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

with no other members, and the values [§4](#4-the-layout) gives, but for `samples` on the
rectilinear grid, whose `chunk_grid` [§4.1](#41-the-array) gives. Chunk keys are
`<array path>/c/<i0>/<i1>/...`. A chunk whose data the file does not contain has no entry (it reads
as the fill value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, which this convention gives ([§4.1](#41-the-array), [§4.2](#42-the-pictures)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis, or for `samples` the `rectilinear` grid [§4.1](#41-the-array) gives |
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
| `attributes` | object | required | a [`Declaration`](#type-declaration) on the root ([§9](#9-attributes)); `{}` on `pictures` |

This document names its arrays' types after this one, by the members it gives (`shape`,
`data_type`, `chunk_grid`'s chunk shape or chunk shapes, `codecs`, `dimension_names` and `attributes`):
[`FlacArray`](#type-flacarray), and a picture's [`SourceArray`](#type-sourcearray)
([§12](#12-source-values-as-arrays)); the members it does not name are as here.

**Codecs.** `codecs` is, by the array:

| array | codecs |
|---|---|
| `samples` | one codec, `sharding_indexed`, as [spec/zarrify.md §2.1](../../spec/zarrify.md#21-virtual-shards) says: the array is sharded, its inner codecs the codec `refkv.stream` of [§14](#14-coded-streams), and its index codecs `{"name": "bytes", "configuration": {"endian": "little"}}` and `{"name": "crc32c"}`; on the rectilinear grid the codec `refkv.stream` alone ([§4.1](#41-the-array)) |
| a picture's | `{"name": "bytes"}` (no `configuration`), for its 1-byte data type ([§12](#12-source-values-as-arrays)) |

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own, or refkv's own, which are named `refkv.<codec>`:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `crc32c` | zarr-python | zarr-python |  |
| `refkv.stream` | refkv | refkv | [§14](#14-coded-streams) |
| `sharding_indexed` | zarr-python | zarr-python |  |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says: none decodes a chunk of FLAC frames with the header that places them
([§14](#14-coded-streams)). refkv's Python package provides its own codecs to zarr-python through
the `zarr.codecs` entry points.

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
  | opaque bytes (binary fields and payloads the convention does not decode) | <a id="type-base64"></a>`Base64` | the string of their base64 encoding (RFC 4648 §4, with padding) |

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

## 12. Source values as arrays

A value that is too large for JSON, that is a column of numbers, or that is opaque is an array. In
this convention such a value is a PICTURE block's data, opaque, and its array is not on the source
metadata node but under the root's group `pictures` ([§4.2](#42-the-pictures)). Each such array's
`zarr.json` is as in [§10](#10-arrays), with `fill_value` 0, `codecs` `[{"name": "bytes"}]` (its
data type is of one byte), and the `dimension_names` `["byte"]`. Its attributes are empty.

<a id="type-sourcearray"></a>**`SourceArray`**, such an array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) but for these members:

| member | type | presence | value |
|---|---|---|---|
| `fill_value` | number | required | `0` |
| `codecs` | array of object | required | `[{"name": "bytes"}]`, for its one-byte data type |
| `dimension_names` | array of string | required | `["byte"]` |
| `attributes` | object | required | `{}` |

Its form:

| form | node | data type | shape | dimension names | chunk shape |
|---|---|---|---|---|---|
| <a id="type-bytes"></a>bytes | array | `uint8` | `[n]`, `n ≥ 1` | `["byte"]` | `[ceil(n / k)]`, `k = ceil(n / 2^24)` |

**Bytes** (a value the convention does not decode) are a 1-D `uint8` array, dimension `byte`, of
the value's length `n` (at least 1). With `k = ceil(n / 2^24)` chunks of `ceil(n / k)` bytes each,
the last chunk is padded with zero bytes: Zarr stores edge chunks whole.

What each chunk holds is these bytes. A producer references them in the source where it can, and
copies them where it must.

## 13. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by the format's own
specification. A FLAC source is a file ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): the entry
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
below it would reject the input; this convention presents none there, its only nodes being the
root, `samples` and `pictures` with its arrays ([§4](#4-the-layout)).

## 14. Coded streams

The array-to-bytes codec `refkv.stream` decodes a chunk of coded frames: the frames it decodes to,
after the frames before them that a decoder must decode first, its **lead-in**. A FLAC frame
([§2](#2-the-stream)) decodes alone, so a chunk of FLAC frames needs no lead-in.

**The codec.** `{"name": "refkv.stream", "configuration": C}`, where `C` is a
<a id="type-streamconfiguration"></a>**`StreamConfiguration`**:

| member | type | presence | value |
|---|---|---|---|
| `format` | string | required | the coding of the frames: `"flac"` (FLAC frames, [RFC 9639 §9](https://www.rfc-editor.org/rfc/rfc9639#section-9)) |
| `setup` | string | required | the decoder's configuration, base64 ([RFC 4648 §4](https://www.rfc-editor.org/rfc/rfc4648#section-4)): `fLaC` and the stream's STREAMINFO block, header included (42 bytes: the form ffmpeg's decoder and WebCodecs' `description` take) |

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
position, and a frame whose output follows the one before it (`s` samples on) one or two. A header
that ends inside a varint, or whose sizes do not add up to the bytes after it, is an error.

**Decoding a chunk.** A FLAC decoder, set up with `setup` and in its initial state, is given the
frames in order, one frame each time. Each frame decodes to `s` samples of each channel, its block
size. The output of frame `k` goes to the chunk's rows from `position[k]` on, along the array's
first axis: the `s` rows from `position[k]`, `[s, channels]`. A frame of position −1 is decoded and
its output dropped: it is the chunk's lead-in. Every row no frame fills is the fill value: the rows
past the array's end in its last chunk, and the rows of a frame the decoder gives no output for. An
output that does not fit its rows, or whose shape is not the array's, is an error. The outputs are
the decoder's own samples, with no conversion: the stream's integer samples, of the bits per sample
the setup gives, in the array's signed integer type (a decoder that gives them in the high bits of
a wider integer is shifted back).

The outputs are placed by the frame each comes from, whatever order the decoder gives them in. A
decoder that cannot say which frame an output comes from does not decode this codec. Nor does one
whose output for a frame depends on more than a bounded run of the frames before it. ffmpeg's FLAC
decoder (the implementations' decoder, through PyAV) decodes it.

**Determinism.** A chunk decodes to the same values every time, and to the values a decoder of the
whole stream gives (FLAC decoding is exact by its standard; a FLAC frame depends on no other, so it
needs no lead-in).

**Producing a chunk.** This convention says which frames are a chunk's own, where each one's output
goes, and which frames before them are its lead-in ([§8.2](#82-shards)). A zarrifier writes the
header as a literal range, then the frames as ranges of the source, a frame that starts where the
one before it ends extending that one's range. The bytes between two frames of the source are in no
range, so a decoder never sees them: one that looked for a run of frames to lock onto would drop the
frames before them, and one that reset its state would decode the frame after them from nothing.
The header holds the frames' sizes and positions, which are the source's structure, not its samples
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)).
