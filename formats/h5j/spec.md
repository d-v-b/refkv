# H5J

The Zarr layout of a Janelia H5J file (`.h5j`): an HDF5 file whose channels are each an MP4 file of
monochrome HEVC, a picture a slice of a confocal stack, as Janelia's FlyLight project and the
Janelia Workstation write them and the Fiji H5J loader (JaneliaSciComp/H5J_Loader_Plugin) reads
them. The rules it shares with refkv's other conventions are stated for it in
[Part 3](#part-3-the-conventions-general-rules). How refkv produces this layout as a reference store, and which files it
accepts, is the H5J profile, [Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `5bd31fac-d92d-452b-bcb6-15ca89c0f931` ·
Schema: [schema.json](schema.json)

Changes: [changes/h5j/](changes/), one file per change.

Added 2026-11-19.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

Each channel is an OME-NGFF image of one level. Its pictures stay in the file as coded HEVC
pictures; the array's codec, `refkv.stream` ([§15](#15-coded-streams)),
decodes them when a chunk is read. The HEVC stream is lossy against the microscope's data: the
arrays are the decoded stream, as every H5J reader gives it. The survey of public files and the
design are in [formats/h5j/plan.md](plan.md).

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§14](#14-the-sources-bytes)), so what the layout does not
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
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"h5j"`, `version` the convention's version, `source.url` the file's URL and `source.size` its size |
| `zarr.json#/attributes/refkv_zarrified/h5j` | attribute | [`H5jRoot`](#type-h5jroot) | the root's source metadata ([§5.1](#51-the-root)) |
| `<name>/zarr.json` | group | [`ImageGroup`](#type-imagegroup) | a channel the profile zarrifies: its image ([§4.1](#41-a-channel), [§8.2](#82-channels)) |
| `<name>/zarr.json#/attributes/ome` | attribute | [`OmeImage`](#type-omeimage) | one level, the array `0`, with the axes, scale and `omero` channel of [§4.1](#41-a-channel) |
| `<name>/zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `<name>/zarr.json#/attributes/refkv_zarrified` | attribute | [`NodeProperty`](#type-nodeproperty) | the channel's property |
| `<name>/zarr.json#/attributes/refkv_zarrified/h5j` | attribute | [`H5jChannel`](#type-h5jchannel) | the channel's source metadata ([§5.2](#52-a-channel)) |
| `<name>/0/zarr.json` | array | [`H5jArray`](#type-h5jarray) | the channel's slices ([§4.1](#41-a-channel)) |
| `<name>/0/c/<q>/0/0` | chunk | [`H5jChunk`](#type-h5jchunk) | every chunk of the slices ([§8.4](#84-chunks)) |
| `refkv_source/file` | object | the reference `(0, 0, Z)`, `Z` the file's size | [the source's entries](#table-source): the file's bytes, whole ([§5](#5-source-metadata)) |

| placeholder | value |
|---|---|
| `<name>` | the channel's dataset's name, `Channel_<n>` |
| `<q>` | the chunk's index along `z`, in decimal, from 0 |

## 1. Declaration

The root and each channel's group declare the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)). Its CMO is:

```json
{
  "uuid": "5bd31fac-d92d-452b-bcb6-15ca89c0f931",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/h5j/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/h5j/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a H5J source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"5bd31fac-d92d-452b-bcb6-15ca89c0f931"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/h5j/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-h5j-v<N>/formats/h5j/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/h5j/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-h5j-v<N>/formats/h5j/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a H5J source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

There are no other members. The convention's version is in the URLs, and changes as
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**, says.

## 2. The source

An H5J file is an HDF5 file ([hdf5.md](../hdf5/spec.md) reads it as one) with this layout, as the writers
of the public files make it:

| object | what it holds |
|---|---|
| the root group | the attributes `channel_spec` (a letter a channel: `s` signal, `r` reference), `unit` (`micron`), `voxel_size` (three numbers: x, y, z), `image_size` (three numbers: x, y, z), and others the writer adds (`objective`, `area`, `owner`, `sample_id`, `alignment_space`) |
| `/Channels` | a group, with the integer attributes `width`, `height`, `frames`, `pad_right` and `pad_bottom`, each an array of one element |
| `/Channels/Channel_<n>` | a channel: a contiguous dataset of one dimension of `uint8`, with the attribute `content_type` (`signal` or `reference`), whose bytes are a whole MP4 file ([mp4.md](../mp4/spec.md)) of one HEVC video track |

The MP4 file's offsets are from the start of the dataset's bytes, so a sample at offset `o` of the
MP4 file is at `a + o` of the H5J file, `a` the dataset's address (with the base address,
[hdf5.md §8.2](../hdf5/spec.md#82-reading)).

**The pictures.** The track's pictures are 4:0:0 (monochrome) HEVC of 8, 10 or 12 bits; the
public files' are 12 bits, HEVC's range extensions profile. Picture `k` in presentation order
([mp4.md §4.1](../mp4/spec.md#41-video-tracks)) is slice `z = k`, as the Fiji loader takes the decoder's
pictures in the order it outputs them.

**The padding.** An encoder codes a picture of a size that is a whole number of its blocks, so the
writer pads each slice on the right and at the bottom, and records the padding in `/Channels`'s
`pad_right` and `pad_bottom`. A slice is the coded picture, `W` by `H` (the sample entry's `width`
and `height`), less the padding: `W − pad_right` by `H − pad_bottom`, the columns and rows from the
picture's top left. This is the Fiji loader's rule. The root's `image_size` is not: in a public
file it holds the coded size where `/Channels`'s `width` and `height` hold the slice's
([formats/h5j/plan.md §1.4](plan.md#14-padding-and-the-true-size)). Both are
kept as source metadata ([§5](#5-source-metadata)) and neither is read.

## 3. Data types

A slice's samples are the decoder's ([§15](#15-coded-streams)):
`uint8` for 8 bits, `uint16` for 10 or 12, from 0 to 2^D − 1 (`D` the bit depth), not scaled.

## 4. The layout

The root is a group with no image of its own. Each channel the profile zarrifies
([§8.2](#82-channels)) is an image at its dataset's name.

### 4.1 A channel

A channel of `N` pictures of `W` by `H` coded samples of `D` bits, with the padding `pad_right`
and `pad_bottom` (each 0 when `/Channels` lacks it), is an image of one array, `0`, its axes `z`,
`y` and `x`.

**The image.** Its `ome` ([`OmeImage`](#type-omeimage), OME-NGFF 0.5) has one
multiscale: `name` the channel's name, the axes `z`, `y` and `x` of type `space`, and one dataset,
`0`, of one scale transformation:

- the scale is `[v_z, v_y, v_x]` when the root's `voxel_size` is three numbers `[v_x, v_y, v_z]`,
  each finite and greater than 0; else `[1, 1, 1]`;
- each axis has the unit of the root's `unit` when it is one of `micron`, `microns`,
  `micrometer`, `um`, `µm` (`"micrometer"`), `nanometer`, `nm` (`"nanometer"`), `millimeter` or
  `mm` (`"millimeter"`); else no unit ([§12](#12-units)).

Its `omero` has one channel: `label` the dataset's `content_type` attribute when it is text, else
the channel's name; `color` `"FFFFFF"`; `active` `true`; and the window `0` to `2^D − 1` shown
whole.

<a id="type-h5jarray"></a>**`H5jArray`**, the `zarr.json` of `0`: an
[`ArrayDocument`](#type-arraydocument) with these members, `L_q` the length of
chunk `q` ([§8.4](#84-chunks)):

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `[N, H − pad_bottom, W − pad_right]` |
| `data_type` | string | required | `"uint8"` when `D` is 8, `"uint16"` when it is 10 or 12 |
| `chunk_grid` | object | required | when every `L_q` but the last is `L_0` and the last at most `L_0`, the regular grid of chunk shape `[L_0, H, W]`; otherwise the zarr-extensions `rectilinear` grid, exactly `{"name": "rectilinear", "configuration": {"kind": "inline", "chunk_shapes": [T, H, W]}}`, `T` written as [mp4.md §4.1](../mp4/spec.md#41-video-tracks) writes it |
| `codecs` | array of object | required | `[{"name": "refkv.stream", "configuration": {"format": "hevc", "setup": S, "plane": "y"}}]`, a [`StreamConfiguration`](#type-streamconfiguration), `S` the base64 of the payload of the sample entry's `hvcC` box |
| `dimension_names` | array of string | required | `["z", "y", "x"]` |
| `fill_value` | integer | required | `0` |
| `attributes` | object | required | `{}` |

A chunk is `[L_q, H, W]`, the coded pictures whole: the padding's columns and rows are past the
array's end along `y` and `x`, so a reader drops them, and no codec crops a picture.

<a id="type-h5jchunk"></a>**`H5jChunk`**: a `refkv.stream` chunk
([`StreamChunk`](#type-streamchunk)) of the channel's samples, as
[§8.4](#84-chunks) gives them.

## 5. Source metadata

The HDF5 attributes are written as the HDF5 convention writes them
([hdf5.md §6](../hdf5/spec.md#6-attributes)). Everything else the file holds is in its bytes, which the
hierarchy references at `refkv_source/file` ([§14](#14-the-sources-bytes)).

### 5.1 The root

<a id="type-h5jroot"></a>**`H5jRoot`**, the root's source metadata:

| member | type | presence | value |
|---|---|---|---|
| `attributes` | object | required | the root group's attributes |
| `channels_attributes` | object | required | `/Channels`'s attributes |
| `channels` | array of [`H5jChannelListing`](#type-h5jchannellisting) | required | each channel, in order of `n` |

<a id="type-h5jchannellisting"></a>**`H5jChannelListing`**, a channel:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | its dataset's name |
| `path` | string or null | required | its group's path when the profile zarrifies it; else null |
| `reason` | string or null | required | null when the profile zarrifies it; else why not ([§8.2](#82-channels)) |

### 5.2 A channel

<a id="type-h5jchannel"></a>**`H5jChannel`**, a channel group's source metadata:

| member | type | presence | value |
|---|---|---|---|
| `dataset` | string | required | `Channels/<name>` |
| `offset` | integer | required | where its dataset's bytes, the MP4 file, start in the H5J file |
| `length` | integer | required | the dataset's bytes |
| `attributes` | object | required | the dataset's attributes |
| `brand` | object or null | required | the MP4 file's brands, as [mp4.md §5.1](../mp4/spec.md#51-the-root)'s `brand`, or null without an `ftyp` box |
| `movie_timescale` | integer | required | the MP4 file's `mvhd` box's timescale |
| `movie_duration` | [`Integer`](#type-integer) | required | its `mvhd` box's duration |
| `track` | object | required | the track, as [mp4.md §5.2](../mp4/spec.md#52-the-tracks) gives a video track's `id`, `codec`, `format`, `timescale`, `duration`, `edits`, `width`, `height`, `chroma` (`"4:0:0"`), `bit_depth`, `profile`, `level` and `sync_samples`, and `frames`, its pictures |
| `chunk_frames` | integer | required | `F` of [§8.4](#84-chunks) |

### 5.4 Equivalence

Two outputs are equivalent as [spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)
says.

## 6. Example

The public file `SS21347-20151117_32_D4-m-20x-brain-Split_GAL4-JRC2018_Unisex_20x_HR-aligned_stack.h5j`
of FlyLight's Split-GAL4 Omnibus Broad release (7,666,989 bytes) has two channels of 174 pictures
of 1216 × 568 coded samples of 12 bits, padded by 6 on the right and 2 at the bottom. Its entries,
in part:

```
zarr.json                     the root: H5jRoot, channels Channel_0 and Channel_1
Channel_0/zarr.json           ome: axes z, y, x in micrometer, scale [1.0, 0.5189161, 0.5189161];
                              omero: "signal", window 0 to 4095
Channel_0/0/zarr.json         shape [174, 566, 1210], uint16, chunks [24, 568, 1216], refkv.stream hevc y
Channel_0/0/c/0/0/0 … c/7/0/0 eight chunks of 24 pictures, the last of 6; chunk q decodes from picture 0
Channel_1/…                   "reference", the same shape
refkv_source/file             the file's 7,666,989 bytes, whole
```

## 7. What the layout does not express

This section is informative.

- **One array of channels.** OME-NGFF wants an image's channels on one axis of one array; a
  `refkv.stream` chunk decodes one stream into rows along its first axis, so each channel is an
  image of its own. The root lists them.
- **The other attributes' meanings.** `channel_spec`, `image_size`, `objective`, `alignment_space`
  and the rest are recorded, not interpreted.
- **The time stamps.** The pictures' presentation times order the slices and mean nothing more;
  they are in the file's bytes, and no array holds them.
- **Pictures of chroma.** A channel of 4:2:0 or 4:2:2 pictures, which no public file has, is not
  zarrified ([§8.2](#82-channels)).

# Part 2. The profile

## 8. H5J profile

The profile reads the file as the HDF5 profile does ([hdf5.md §8](../hdf5/spec.md#8-hdf5-profile)): every
check of that profile rejects an H5J file too. Then it reads each channel's MP4 file as the MP4
profile does ([mp4.md §8](../mp4/spec.md#8-mp4-profile)), each read moved by the dataset's address.

### 8.1 Choosing the profile

The profile has no signature. The HDF5 profile chooses it ([hdf5.md §8.1](../hdf5/spec.md#81-choosing-the-profile);
its registry entry's `chosen_by` is `hdf5`): an HDF5 file that is not an Imaris file, whose root
group has a link `Channels` (hard, or soft through hard links) to a group with at least one link,
every one of them named `Channel_<n>` (`n` one to nine decimal digits), is taken for an H5J file. A
structure on that path that can't be read makes the file no H5J file. The names are generic, so the
channels confirm the choice: a file taken for an H5J file with no channel to present
([§8.3](#83-checks)) is the HDF5 profile's, whose output it then has; one past the budget of
channels is refused. A file named as the H5J
profile's input ([spec/zarrify.md §1.7](../../spec/zarrify.md#17-named-inputs-and-layouts)) that is not an
H5J file is rejected: `not an H5J file: the root has no group Channels of links Channel_<n>`.

The profile reads one file. The files an H5J file names, by external links or external storage
([hdf5.md §8.6](../hdf5/spec.md#86-external-files)), are not read: the HDF5 profile's rules for a file
whose siblings are not found apply. A store run of the HDF5 profile reads every file it reads as
HDF5, an H5J file among them.

### 8.2 Channels

A channel is each object `/Channels/Channel_<n>`, in order of `n`. It is zarrified unless one of
these holds, checked in this order; the first that holds is its **reason** ([§5.1](#51-the-root)):

- it is no dataset: `not a dataset of bytes`;
- its data type is not `uint8`, or it has other than one dimension;
- its storage is not contiguous (compact, chunked, external or not allocated);
- the MP4 profile's parser rejects its bytes, read as a file, or finds that the file names other
  files: `its MP4 file: ` and the rejection, or `its MP4 file names other files`;
- refkv's MP4 convention zarrifies none of its tracks ([mp4.md §8.2](../mp4/spec.md#82-tracks)):
  `its MP4 file: ` and the rejection;
- the MP4 file has other than one track;
- the MP4 profile doesn't zarrify the track ([mp4.md §8.2](../mp4/spec.md#82-tracks)): its reason;
- the track is not H.264, HEVC, AV1 or VP9 video;
- its pictures are not 4:0:0;
- `/Channels`'s `pad_right` or `pad_bottom` is not one integer of at least 0;
- `pad_right` is not less than `W`, or `pad_bottom` not less than `H`.

A channel's MP4 file past a budget the MP4 profile checks as it reads the file (its boxes',
[mp4.md §8.1](../mp4/spec.md#81-boxes), and `mp4.jpeg_head`) is no channel's reason: the input is
refused with that budget's error, which names its limit, and which the caller raises to read the
channel ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)). So is a file of one track past
a budget of the check of its tracks (`mp4.max_group`, [mp4.md §8.2](../mp4/spec.md#82-tracks)); a
file of other than one track has the reason that it has other than one track, whatever its tracks'
budgets of that check.

### 8.3 Checks

In this order, after the HDF5 profile's checks that its parser makes, and before those that its
hierarchy's nodes make (a dataset's or an attribute's that does not read, the budget of strings, or
data outside the file). A file the HDF5 profile took for an H5J file
([§8.1](#81-choosing-the-profile)) that fails the second is the HDF5 profile's instead; a file named
as the H5J profile's input is rejected with the message.

1. **Channels:** at most 1024, the budget `h5j.max_channels`, which a caller raises
   ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): past it, the input is refused,
   whichever way the profile was chosen, `budget: more than 1024 channels (limit
   "h5j.max_channels")`.
2. **A channel:** the profile zarrifies at least one ([§8.2](#82-channels)): the message names each
   channel's reason, joined by `; `:
   `no channel can be zarrified: Channel_0: its pictures are 4:2:0, not 4:0:0 (monochrome)`.

### 8.4 Chunks

A channel's chunks are those of the MP4 profile's `y` array of its track
([mp4.md §4.1](../mp4/spec.md#41-video-tracks), [§8.3](../mp4/spec.md#83-chunks)): at most
`F = min(256, max(1, floor(2^25 / (W × H × B))))` pictures (`B` the bytes of a sample), cut at the
sync samples' presentation indexes, each chunk the `refkv.stream` chunk of its pictures and their
lead-in, its frames ranges of the H5J file. The public files have one or two sync samples, so a
chunk past the first decodes from picture 0.

### 8.5 Summary

This section is informative. Both implementations print a one-line JSON summary, with these
members:

| member | value |
|---|---|
| `channels` | for each channel zarrified, its `name`, `path`, `frames`, `chunkFrames` and `chunks` |
| `skipped` | for each other, its `name` and `reason` |

### 8.6 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the file: the HDF5 profile's
([hdf5.md §8.7](../hdf5/spec.md#87-the-description)), with one more member, `h5j`, whose `channels` are
each channel `/Channels/Channel_<n>`, in order of `n`:

| member | value |
|---|---|
| `name`, `path` | its name, `Channel_<n>`, and its object's path, `Channels/Channel_<n>`, among the HDF5 description's `objects`, which give its attributes |
| `offset`, `length` | where its contiguous data is in the file, and its bytes; 0 and 0 of one whose bytes are not read (`unread` without an MP4 file's rejection) |
| `unread` | why its bytes are not read as an MP4 file, or null: one of the first four reasons of [§8.2](#82-channels), or that its data does not read or lies outside the file, or why the HDF5 hierarchy has no node of it |
| `mp4` | the MP4 profile's description of its bytes read as a file ([mp4.md §8.5](../mp4/spec.md#85-the-description)), each IR element it names (a track's `trak` and `first`) the H5J file's IR's
([formats/h5j/source-model.md](source-model.md)), or null when `unread` is not |

It holds none of an output's decisions: which channels are zarrified and each one's reason
([§8.2](#82-channels)), the padding, and the arrays' data types, shapes, chunks and codecs
([§4](#4-the-layout)) are the projection's, made from the description through refkv's plan of the
file. The profile's check of [§8.3](#83-checks) that some channel is zarrified, which chooses the
profile ([§8.1](#81-choosing-the-profile)), needs the reasons too: the parser and the plan find them
from the description by the same rules. The parser reads the channels from the HDF5 description,
not from the hierarchy. A channel that the hierarchy has no node of has an `unread`, and the plan
leaves it out.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 9. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in this
convention, each channel's group ([§1](#1-declaration)). A node that declares it has, in its
attributes, the members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on a channel's group |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "h5j", "version": N, "source": {"url": "<U>", "size": Z}, "h5j": S}
```

and on any other node `{"h5j": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§5](#5-source-metadata) specifies: what the file
holds for that node, translated by [§13](#13-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"h5j"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"h5j"` | [`H5jRoot`](#type-h5jroot) | required | `S`, the root's source metadata ([§5.1](#51-the-root)) |

<a id="type-nodeproperty"></a>**`NodeProperty`**, a channel's group's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"h5j"` | [`H5jChannel`](#type-h5jchannel) | required | `S`, the channel's source metadata ([§5.2](#52-a-channel)) |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the file |
| `size` | integer | required | `Z`, the file's size in bytes, after `url` ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§14](#14-the-sources-bytes)) |

There are no other members. The property holds no time and nothing about the program that made
the hierarchy, so that two conforming producers make equivalent hierarchies from the same source. A
separate convention records the program, on the root only: [spec/provenance.md](../../spec/provenance.md),
whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else (the root's); that layout is what a producer
of the format writes. A reader ignores the members it does not know, and the convention's JSON
Schema accepts them without checking them.

**The source metadata node.** The group `refkv_source`, a child of the root, would hold the
source's metadata that grows with the data and the source's values kept as arrays. This convention
keeps neither, so the node's `zarr.json`, which exists only when it has source metadata or arrays,
does not exist. The references to the source's bytes are under it, as keys that are not nodes
([§14](#14-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where the convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§11](#11-images)) | each channel's image |
| `zarr_conventions` | [`Declaration`](#type-declaration) | the nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, the file's HDF5
attributes among them ([§5](#5-source-metadata)), so it can neither collide with nor masquerade as
the target formats' metadata.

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

with no other members, and the values [§4.1](#41-a-channel) gives (the `chunk_grid` may be the
`rectilinear` grid it gives instead). Chunk keys are `<array path>/c/<i0>/<i1>/...`. A chunk whose
data the file does not contain has no entry (it reads as the fill value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type ([§3](#3-data-types)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis, or the `rectilinear` grid [§4.1](#41-a-channel) gives |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number | required | `0` |
| `codecs` | array of object | required | the codec below |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}` |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json`, the root's (a channel's
is an [`ImageGroup`](#type-imagegroup), [§11](#11-images)):

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | a [`Declaration`](#type-declaration) ([§9](#9-attributes)) |

[`H5jArray`](#type-h5jarray) names the array's type after this one, by the members it gives; the
members it does not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that order: `t` (time), `c`
(channel), `z`, `y`, `x` (space). `y` and `x` are always present; a channel's are `z`, `y` and `x`
([§4.1](#41-a-channel)).

**Codecs.** `codecs` is one codec, `refkv.stream` ([§15](#15-coded-streams)), an array-to-bytes
codec, with the configuration [§4.1](#41-a-channel) gives.

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: refkv's own, which are named `refkv.<codec>`:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `refkv.stream` | refkv | refkv | [§15](#15-coded-streams) |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says (no codec of the others decodes a run of coded pictures with its lead-in). refkv's Python
package provides its own codecs to zarr-python through the `zarr.codecs` entry points.

## 11. Images

Each channel is an image: a group whose `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M}}`, where `M` is the OME-NGFF 0.5
object below. The image's other attributes are those of [§9](#9-attributes) (the convention's
declaration and property), and no other member is allowed. `M` is:

```json
{
  "version": "0.5",
  "multiscales": [{
    "name": "...",
    "axes": [{"name": "z", "type": "space", "unit": "micrometer"}, ...],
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
| `attributes` | object | required | `ome`, an [`OmeImage`](#type-omeimage), and the members of a [`Declaration`](#type-declaration) |

<a id="type-omeimage"></a>**`OmeImage`**, `M`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`Multiscale`](#type-multiscale) | required | one multiscale |
| `omero` | [`Omero`](#type-omero) | required | next to `multiscales` ([§4.1](#41-a-channel)) |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | the channel's name ([§4.1](#41-a-channel)) |
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's array, in its order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | one level, the array `0` |

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"z"`, `"y"` or `"x"` (**Axes**, [§10](#10-arrays)) |
| `type` | string | required | `"space"` |
| `unit` | string | optional | an OME-NGFF unit ([§12](#12-units)), only when [§4.1](#41-a-channel) gives one |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | `"0"` |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale) |

<a id="type-scale"></a>**`Scale`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"scale"` |
| `scale` | array of number | required | one number per axis |

<a id="type-omero"></a>**`Omero`**:

| member | type | presence | value |
|---|---|---|---|
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one channel ([§4.1](#41-a-channel)) |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name: the dataset's `content_type`, or its name ([§4.1](#41-a-channel)) |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB`: `"FFFFFF"` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | required | `0` to `2^D − 1`, shown whole ([§4.1](#41-a-channel)) |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

## 12. Units

An axis's unit is the OME-NGFF unit `micrometer`, `nanometer` or `millimeter` that
[§4.1](#41-a-channel) maps the root's `unit` attribute to. Any other unit gives no unit (the scale
is still used).

## 13. Source metadata as JSON

[§5](#5-source-metadata) lists, for each node, the file's fields and how each becomes a member of
`S`. Unless it says otherwise:

- **Names.** A field's member is named as the section names it, and members appear in the order
  the section lists them. A field the source does not have is absent (not `null`). The order of an
  object's members is not significant: producers compare JSON values
  ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)), and a JavaScript producer
  cannot keep integer-like names in place.
- **Values** become JSON by their kind, as the table says; this document names these types in its
  own tables:

  | kind of value | type | JSON |
  |---|---|---|
  | an integer | <a id="type-integer"></a>`Integer` | a JSON integer (an optional `-` and decimal digits, without a fraction or an exponent) of its exact value, whatever its magnitude |
  | a name taken from the source (an HDF5 attribute's name, a member of an `attributes` object, [§5](#5-source-metadata)) | <a id="type-name"></a>`Name` | a string: its bytes read as UTF-8 if they are valid UTF-8, else as ISO 8859-1 (each byte `b` the code point U+00`bb`), with no tag |
  | an array of values | `array of T` | an array, in order |

- **Names from the source.** Two names of one object that read alike, though their bytes differ
  (`C3 A9` and `E9` both read `é`), are not read as one name: what the hierarchy records under
  that name, its value and its datatype, is not specified, and a reader MUST NOT rely on it. A
  source whose names are valid UTF-8 has no such names.

Producers compare these as JSON values: numbers by their values (an integer exactly, every digit),
strings by their characters ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).

An `Integer` past 2^53 − 1 in magnitude has more digits than a binary64 value holds, so a consumer
that needs its exact value parses integers as big integers. In JavaScript, `JSON.parse` with a
reviver that turns into a `BigInt` only a number whose source text (`context.source`) matches
`^-?(0|[1-9][0-9]*)$` and that lies outside −(2^53 − 1) to 2^53 − 1 (any other number, one with a
fraction or an exponent among them, stays a binary64); an engine whose `JSON.parse` gives a reviver
no source text needs a lossless JSON parser instead. Python's `json` module reads every integer
exactly. An integer of the source's binary fields is within its field's width.

## 14. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by the format's own
specification (HDF5's, and the MP4 file's of each channel). An H5J source is a file
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): the entry `refkv_source/file` is a reference
whose single range is `(0, 0, Z)`, the whole file, `Z` its size, and the root's
[`Source`](#type-source) has the member `size`, `Z`. There is no such entry when `Z` is 0.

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
below it would reject the input; this convention's nodes are the root and the channels, at names
`Channel_<n>` ([§4](#4-the-layout)), so none is there.

## 15. Coded streams

A channel's pictures are HEVC pictures, each coded into a run of bytes that a decoder can only
decode after the pictures it is predicted from, back to the last keyframe. A chunk of the channel's
slices therefore holds the pictures it decodes to and the pictures before them that a decoder must
decode first, its **lead-in**. The array-to-bytes codec `refkv.stream` decodes such a chunk.

**The codec.** `{"name": "refkv.stream", "configuration": C}`, where `C` is a
<a id="type-streamconfiguration"></a>**`StreamConfiguration`**:

| member | type | presence | value |
|---|---|---|---|
| `format` | string | required | the coding of the frames: `"hevc"` (HEVC access units as an MP4 file holds them: each NAL unit preceded by its length, in the length's size the setup gives) |
| `setup` | string | required | the decoder's configuration, base64 ([RFC 4648 §4](https://www.rfc-editor.org/rfc/rfc4648#section-4)): the HEVCDecoderConfigurationRecord (an MP4 file's hvcC box, ISO/IEC 14496-15 §8.3.3.1), which holds the VPS, SPS and PPS and the NAL unit lengths' size (the form WebCodecs' `description` takes) |
| `plane` | string | required | the plane of a decoded picture the array holds: `"y"`, of a 4:0:0 picture, which has no other |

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
position, and a frame whose output follows the one before it (one picture on) one or two. A header
that ends inside a varint, or whose sizes do not add up to the bytes after it, is an error.

**Decoding a chunk.** A decoder of the format, set up with `setup` and in its initial state, is
given the frames in order, one frame each time. Each frame decodes to one picture or none. The
output of frame `k` goes to the chunk's row `position[k]`, along the array's first axis:
`[1, height, width]` of the plane. A frame of position −1 is decoded and its output dropped: it is
the chunk's lead-in. Every row no frame fills is the fill value: the rows past the array's end in
its last chunk, and the rows of a frame the decoder gives no output for. An output that does not
fit its rows, or whose shape is not the array's, is an error. The outputs are the decoder's own
samples, with no conversion: the `y` plane of a 4:0:0 HEVC picture, `uint8` for 8 bits a sample
and `uint16` for 10 or 12, the sample's value (from 0 to 2^bits − 1, not scaled to the type's
range).

The outputs are placed by the frame each comes from, whatever order the decoder gives them in: an
HEVC decoder outputs pictures in presentation order, after a delay, and may emit nothing for a frame
it cannot decode (it skips the RASL pictures of the CRA picture it starts from, and those of a BLA
picture). A decoder that cannot say which frame an output comes from does not decode this codec.
Nor does one whose output for a frame depends on more than a bounded run of the frames before it.
ffmpeg's HEVC decoder (through PyAV) decodes it.

**Determinism.** A chunk decodes to the same values every time, and to the values a decoder of the
whole stream gives: HEVC decoding is exact by its standard.

**Producing a chunk.** [§8.4](#84-chunks) says which frames are a chunk's own, where each one's
output goes, and which frames before them are its lead-in. A zarrifier writes the header as a
literal range, then the frames as ranges of the source, a frame that starts where the one before it
ends extending that one's range. The bytes between two frames of the source are in no range, so a
decoder never sees them: one that looked for a run of frames to lock onto would drop the frames
before them, and one that reset its state would decode the frame after them from nothing. The
header holds the frames' sizes and positions, which are the source's structure, not its samples
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)).
