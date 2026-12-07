# Neuroglancer precomputed

The Zarr v3 layout of a Neuroglancer precomputed volume, and its `info` document. The rules this
convention shares with refkv's other conventions are stated in
[Part 3](#part-3-the-conventions-general-rules), for it alone. How refkv produces this layout as a reference store from a listed store is
the precomputed profile, [Part 2](#part-2-the-profile) below. The format is the one Neuroglancer's
[precomputed documentation](https://github.com/google/neuroglancer/tree/master/src/datasource/precomputed)
defines, cited here as "the format", with its
[sharded format](https://github.com/google/neuroglancer/blob/master/src/datasource/precomputed/sharded.md)
and its
[compressed segmentation format](https://github.com/google/neuroglancer/blob/master/src/sliceview/compressed_segmentation/README.md).

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `c499987a-9518-4b2b-a804-a70a8de1a911` ·
Schema: [schema.json](schema.json)

Changes: [changes/precomputed/](changes/), one file per change.

Added 2026-11-03.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§17](#17-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is on the source metadata node ([§12](#12-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

This convention gives a layout only to the volumes that meet its requirements. Where it says that
"the input is rejected", a store that fails has no layout under this convention, and the profile
rejects it. A scale it cannot present does not reject the store: the scale is recorded, with its
reason, and its objects are kept ([§3.3](#33-scales-that-are-not-presented)).

A precomputed volume is a store with an `info` document at its root and one directory per
**scale**. Each scale is a 3-D grid of **chunks** along x, y and z, with channels as a fourth
dimension inside each chunk. A scale stores its chunks in one of two ways:

- **unsharded**: one object per chunk, named for the voxels it holds;
- **sharded**: many chunks in one **shard** object, found through the shard's own two-level index.

Connectomics volumes hold very many chunks. BANC has 690 million, 518 million of them in its finest
scale, so a layout with a reference per chunk would be a store of billions of bytes that takes
hundreds of thousands of requests to build. This layout has one reference per **object** instead, and reads a shard's index
when a chunk is read, as Neuroglancer does. A shard is one Zarr chunk, read by the codec
`refkv.precomputed` ([§6](#6-the-codec-refkvprecomputed)). The output comes from `info` and the
store's listing alone: the profile reads no chunk and no shard.

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`PrecomputedRoot`](#type-precomputedroot) | the root |
| `zarr.json#/attributes/ome` | attribute | [`PrecomputedOme`](#type-precomputedome) | the presented scales as one image ([§5](#5-the-image)), when any is presented |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | `[C]`, `C` the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"precomputed"`, `version` the convention's version, `source.url` the store's URL, ending in `/` |
| `zarr.json#/attributes/refkv_zarrified/precomputed` | attribute | [`PrecomputedInfo`](#type-precomputedinfo) | the root's source metadata ([§7](#7-source-metadata)) |
| `<n>/zarr.json` | array | [`PrecomputedArray`](#type-precomputedarray) | presented scale `n` ([§3](#3-scales)) |
| `<n>/zarr.json#/attributes/refkv_zarrified/precomputed` | attribute | [`PrecomputedScale`](#type-precomputedscale) | the scale's source metadata ([§7](#7-source-metadata)) |
| `<n>/c/<coords>` | chunk | [`PrecomputedChunk`](#type-precomputedchunk) | each chunk object ([§3.2](#32-chunk-objects)) or shard ([§4.3](#43-shards-as-zarr-chunks)) of the scale |
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node, present when it has source metadata ([§7.1](#71-the-source-metadata-node)) |
| `refkv_source/zarr.json#/attributes/refkv_zarrified/precomputed` | attribute | [`PrecomputedListing`](#type-precomputedlisting) | `refkv_source`'s source metadata ([§7.1](#71-the-source-metadata-node)) |
| `refkv_source/objects/<k>` | object | [the reference `(i, 0, s)`](#table-source) | `info` and each other object, kept whole ([§8](#8-other-objects), [§17](#17-the-sources-bytes)) |

| placeholder | value |
|---|---|
| `<n>` | a presented scale's place in the image, `0`, `1`, ..., full resolution first ([§5](#5-the-image)) |
| `<coords>` | the Zarr chunk's indexes: `<z>/<y>/<x>`, or `0/<z>/<y>/<x>` with more than one channel, each in decimal without leading zeros; it stands for 3 or 4 segments |
| `<k>` | an object's key, its last segment escaped ([§17](#17-the-sources-bytes)); it stands for one or more segments |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source metadata
([§7](#7-source-metadata)) as the member `"precomputed"`, and so does `refkv_source` when it has
source metadata ([§7.1](#71-the-source-metadata-node)). Each array declares it with
`{"precomputed": S}`. Its CMO is:

```json
{
  "uuid": "c499987a-9518-4b2b-a804-a70a8de1a911",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/precomputed/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/precomputed/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a Neuroglancer precomputed source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables) says how to read
this and the other type tables), with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"c499987a-9518-4b2b-a804-a70a8de1a911"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/precomputed/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-precomputed-v<N>/formats/precomputed/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/precomputed/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-precomputed-v<N>/formats/precomputed/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a Neuroglancer precomputed source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, its tags and the URLs at each, and what a reader does with a version it
does not know, are those of [spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and
versions**.

## 2. The info document

The store's object `info` is read as [spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents)
says. These members hold for every volume, or the input is rejected:

| member | type | requirement |
|---|---|---|
| `@type` | string | absent, or `"neuroglancer_multiscale_volume"`. A store of meshes, skeletons or annotations has another `@type` and no volume to present |
| `type` | string | any string; `"image"` adds the image's channel windows ([§5](#5-the-image)), and `"segmentation"` is the other value real volumes use |
| `data_type` | string | one of `uint8`, `int8`, `uint16`, `int16`, `uint32`, `int32`, `uint64`, `int64`, `float32`, `float64`, the Zarr `data_type` of the same name |
| `num_channels` | integer | from 1 to 65535, the budget `precomputed.max_channels`, which a caller raises ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)) |
| `scales` | array | not empty |

Every other member (`mesh`, `skeletons`, `segment_properties` and those a writer adds) is kept in
the source metadata ([§7](#7-source-metadata)).

## 3. Scales

Each element of `scales` is a **scale**. It is **presented** as an array when all of the
conditions of [§3.3](#33-scales-that-are-not-presented) hold. Its members:

| member | type | meaning |
|---|---|---|
| `key` | string | the scale's directory in the store, a path of one or more segments |
| `size` | 3 integers | the volume's size in voxels along x, y and z |
| `resolution` | 3 numbers | a voxel's size in nanometers along x, y and z |
| `voxel_offset` | 3 integers | the coordinates of the volume's first voxel; 0 when absent |
| `chunk_sizes` | array of 3 integers | the chunk sizes; the first is the one the layout uses. The format lets a scale be read in any of them, each holding the same voxels |
| `encoding` | string | how a chunk's voxels are coded: `raw`, `jpeg`, `png`, `compressed_segmentation`, `compresso`, `crackle`, `jxl`, `fpzip`, `zfpc` or `kempressed` are presented |
| `compressed_segmentation_block_size` | 3 integers | that encoding's block size |
| `sharding` | object | the shards ([§4](#4-shards)); absent for an unsharded scale |

### 3.1 The array

With `(sx, sy, sz)` the `size`, `(cx, cy, cz)` the first chunk size, `C` the `num_channels` and
`(kx, ky, kz)` the chunks a Zarr chunk holds (1 each for an unsharded scale, its box for a sharded
one, [§4.2](#42-a-shard-is-a-box-of-chunks)), the array's axes run from the slowest to the fastest
as the format stores them, so that no codec has to transpose a raw chunk. The channel axis is left
out of a volume of one channel.

<a id="type-precomputedarray"></a>**`PrecomputedArray`**, an [`ArrayDocument`](#type-arraydocument)
with:

| member | value |
|---|---|
| `shape` | `[sz, sy, sx]`, or `[C, sz, sy, sx]` when `C > 1` |
| `data_type` | `info`'s `data_type` |
| `chunk_grid`'s chunk shape | `[kz × cz, ky × cy, kx × cx]`, with `C` first when `C > 1` |
| `fill_value` | `0`, what the format's readers give for a missing chunk |
| `codecs` | `[{"name": "refkv.precomputed", "configuration": X}]`, `X` a [`PrecomputedCodecConfiguration`](#type-precomputedcodecconfiguration) |
| `dimension_names` | `["z", "y", "x"]`, or `["c", "z", "y", "x"]` when `C > 1` |
| `attributes` | a [`Declaration`](#type-declaration), its source metadata a [`PrecomputedScale`](#type-precomputedscale) |

Index `i` of an axis is the voxel `voxel_offset + i`: the grid of chunks starts at `voxel_offset`.

### 3.2 Chunk objects

An unsharded scale's chunk at position `(i, j, k)` on the grid is the object at
`<key>/<x0>-<x1>_<y0>-<y1>_<z0>-<z1>`, where `x0 = voxel_offset_x + i × cx`, and `x1` is the lesser
of `x0 + cx` and `voxel_offset_x + sx`, likewise for y and z. Each bound is a decimal without
leading zeros, with a leading `-` for a negative value. The name may end in a suffix that names its
content coding, `.gz`, `.br` or `.zstd`, which [§6.3](#63-content-codings) does not rely on. A name
whose bounds are not exactly those of a chunk of the grid is not a chunk object: it is an other
object ([§8](#8-other-objects)), as are the objects of a second chunk size. When two objects name
one chunk (`x` and `x.gz`), the first by its key's UTF-8 bytes is the chunk, and the second is an
other object. An object of size 0 is not used ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)),
so that chunk reads as the fill value.

### 3.3 Scales that are not presented

A scale that fails one of these, tested in order, has no array. It is recorded, with the first
reason that applied, in [`PrecomputedInfo`](#type-precomputedinfo)'s `not_presented`, and its
objects are other objects, referenced whole.

| condition | reason recorded |
|---|---|
| it is an object | `the scale is not an object` |
| `key` is a string | `its key is not a string` |
| `size` is 3 integers from 1 to 2^53 − 1 | `its size is not 3 positive integers` |
| `resolution` is 3 positive numbers | `its resolution is not 3 positive numbers` |
| `chunk_sizes` is a nonempty array | `its chunk_sizes is not a nonempty array` |
| its first element is 3 integers from 1 to 2^32 − 1 | `its first chunk size is not 3 integers from 1 to 4294967295` |
| `voxel_offset` is absent, or 3 integers | `its voxel_offset is not 3 integers` |
| `encoding` is a string | `its encoding is not a string` |
| `encoding` is one the codec decodes | `its encoding E has no decoder` |
| `jpeg` holds `uint8`, in 1 or 3 channels | `jpeg holds uint8 in 1 or 3 channels, not T in N` |
| `png` holds `uint8` or `uint16`, in at most 4 channels | `png holds uint8 or uint16 in at most 4 channels, not T in N` |
| `compressed_segmentation` holds `uint32` or `uint64` | `compressed_segmentation holds uint32 or uint64, not T` |
| `compressed_segmentation_block_size` is 3 positive integers, for that encoding | `its compressed_segmentation_block_size is not 3 positive integers` |
| `compresso` holds `uint8`, `uint16`, `uint32` or `uint64`, in 1 channel | `compresso holds uint8 to uint64 in 1 channel, not T in N` |
| `crackle` holds `uint8`, `uint16`, `uint32` or `uint64`, in 1 channel | `crackle holds uint8 to uint64 in 1 channel, not T in N` |
| `jxl` holds `uint8`, in 1 channel | `jxl holds uint8 in 1 channel, not T in N` |
| `fpzip` holds `float32` or `float64` | `fpzip holds float32 or float64, not T` |
| `kempressed` holds `float32` or `float64` | `kempressed holds float32 or float64, not T` |
| `zfpc` holds `int32`, `int64`, `float32` or `float64` | `zfpc holds int32, int64, float32 or float64, not T` |
| `key` is a path of nonempty segments, none `.` or `..` | `its key K is not a path within the store` |
| `resolution`'s members are finite | `its resolution is not 3 finite numbers` |
| the grid has fewer than 2^32 chunks along each axis | `its chunk grid is 2^32 chunks or more along an axis` |
| `sharding`, if present, meets [§4.1](#41-the-sharding-object) | the reasons there |
| no earlier presented scale has its `key` | `its key K is an earlier scale's` |

## 4. Shards

### 4.1 The sharding object

| member | type | requirement, or the reason recorded |
|---|---|---|
| (itself) | object | `its sharding is not an object` |
| `@type` | string | `neuroglancer_uint64_sharded_v1`; else `its sharding @type T is not neuroglancer_uint64_sharded_v1` |
| `preshift_bits` | integer | 0 to 64; else `its preshift_bits is not an integer from 0 to 64` |
| `minishard_bits` | integer | 0 to 32; else `its minishard_bits is not an integer from 0 to 32` |
| `shard_bits` | integer | 0 to 64; else `its shard_bits is not an integer from 0 to 64` |
| (those three) | | at most 64 together; else `its preshift_bits, minishard_bits and shard_bits are more than 64 bits` |
| `minishard_index_encoding` | string | `raw` (the default) or `gzip`; else `its minishard_index_encoding E is not raw or gzip` |
| `data_encoding` | string | `raw` (the default) or `gzip`; else `its data_encoding E is not raw or gzip` |
| `chunk_sizes` | | of the scale: one element, as the format requires; else `a sharded scale has more than one chunk size` |
| `hash` | string | `identity`; else `its hash H scatters chunks across shards, so no shard is a box of chunks` |

Then two conditions on the bits, with `b` the bits of the chunk id
([§4.2](#42-a-shard-is-a-box-of-chunks)): `b` is at most 64 (else `its chunk ids need B bits, more
than 64`), and `preshift_bits + minishard_bits + shard_bits` is at least `b` (else `its shards wrap:
chunk ids have B bits, and preshift_bits, minishard_bits and shard_bits name N of them, so that one
shard holds several boxes of chunks`).

### 4.2 A shard is a box of chunks

A chunk's **id** is its compressed Morton code: with the grid `(gx, gy, gz)`, each axis has
`ceil(log2(g))` bits, and the id takes their bits from the lowest, x, then y, then z, in turn,
leaving out an axis whose bits are used up. With the `identity` hash, the format places a chunk by
its id alone:

- its **minishard** is `(id >> preshift_bits) & (2^minishard_bits − 1)`;
- its **shard** is `(id >> (preshift_bits + minishard_bits)) & (2^shard_bits − 1)`.

So the id's lowest `L = preshift_bits + minishard_bits` bits say where a chunk lies in its shard,
and the bits past them say which shard it is in. The lowest `L` bits of a compressed Morton code
are `ax` bits of x, `ay` of y and `az` of z, whatever the other bits are, so every shard holds the
chunks of one box of `(kx, ky, kz) = (2^ax, 2^ay, 2^az)` chunks, aligned to that box's size on the
grid. That box, the shard's own, is the Zarr chunk: a box that runs past the grid is a Zarr chunk
that runs past the array, and every scale of a volume has one. Shards a writer sizes for a scale
holding 8 192 chunks are boxes of 32 × 16 × 16.

A shard's **number** `s` gives its box `(bx, by, bz)` through those same bits: bit `j` of `s` is bit
`L + j` of the id, which goes to the axis and the bit that the id's order gives it, counted from
past that axis's `ax`, `ay` or `az`. A set bit of `s` past the id's bits names no box.

### 4.3 Shards as Zarr chunks

A shard object is at `<key>/<h>.shard`, `<h>` the shard's number in lowercase hexadecimal with
`ceil(shard_bits / 4)` digits (`0` when `shard_bits` is 0). Its Zarr chunk is at the box's
coordinates: `<n>/c/<bz>/<by>/<bx>`, with `0/` first when `C > 1`. An object of that directory whose
name is not of that form, is not canonical, or whose number names no box within the grid is an
other object ([§8](#8-other-objects)). A shard the store does not have has no entry, and reads as
the fill value, like a chunk its shard does not hold.

## 5. The image

The presented scales are the levels of one OME-NGFF image, at `<n>` in ascending order of the
product of `resolution`'s members in binary64, scales of one product in the order of `scales`. A
level's resolution is along z, y, x, with 1 for `c`.

A voxel `i` covers `[i, i + 1) × resolution` in the format, and OME-NGFF places a voxel's center.
So a level's translation along an axis is `(voxel_offset + 0.5) × resolution`, in binary64, and 0
for `c`: the first voxel of a level downsampled by 2 lies over the first two of the level before.

<a id="type-precomputedroot"></a>**`PrecomputedRoot`**, the root's `zarr.json`, a
[`GroupDocument`](#type-groupdocument) whose attributes are a
[`Declaration`](#type-declaration), and `ome`, a
[`PrecomputedOme`](#type-precomputedome), when any scale is presented. A root with no presented
scale is a plain group.

<a id="type-precomputedome"></a>**`PrecomputedOme`**, an [`OmeImage`](#type-omeimage) with:

| member | value |
|---|---|
| `axes` | `c` of type channel, when `C > 1`; `z`, `y` and `x` of type space, with the unit `nanometer`, which the format defines |
| `datasets` | one per presented scale: `path` `"<n>"`, then a [`Scale`](#type-scale) and a [`Translation`](#type-translation) as above |
| `omero` | when `type` is `"image"`: one channel each, `label` its index, `color` `FF0000`, `00FF00` and `0000FF` in a volume of 3 channels and `FFFFFF` otherwise, and for an integer `data_type` the [`Window`](#type-window) of the type's whole range, shown whole |

A `segmentation` has no `omero`: its values are labels, not intensities.

## 6. The codec `refkv.precomputed`

An array-to-bytes codec, which reads a Zarr chunk that is one object of the volume. No other codec
fits: the format's edge chunks are clipped, in a shape only their position gives; its JPEG chunks
hold a volume as one image; and a shard's chunks are found through an index no Zarr sharding codec
reads ([§10](#10-what-the-layout-does-not-express-and-what-was-weighed)).

<a id="type-precomputedcodecconfiguration"></a>**`PrecomputedCodecConfiguration`**, in `info`'s own
terms, x, then y, then z:

| member | type | presence | value |
|---|---|---|---|
| `encoding` | string | required | the scale's `encoding` |
| `size` | 3 integers | required | the scale's `size` |
| `chunk_size` | 3 integers | required | the scale's first chunk size |
| `compressed_segmentation_block_size` | 3 integers | when that is the encoding | the scale's |
| `sharding` | object | when the scale is sharded | `preshift_bits`, `minishard_bits`, `minishard_index_encoding` and `data_encoding`, each given even where `info` leaves the default |

### 6.1 A Zarr chunk's value

<a id="type-precomputedchunk"></a>**`PrecomputedChunk`**, the reference of `<n>/c/<coords>`:

| part | range | value |
|---|---|---|
| the position | literal | the position on the chunk grid of the first chunk the Zarr chunk holds, as 3 little-endian `uint32`, x, y and z |
| the object | source | the chunk object or shard, whole |

A Zarr codec is not told where its chunk lies, and a clipped chunk's shape depends on it, as does a
chunk's id. The position makes each value self-describing, in 12 bytes that no read needs a request
for, as FITS's tile parameters do ([fits §3.3](../fits/spec.md#33-tile-compressed-images)).

### 6.2 Decoding

The decoder reads the position, and for each chunk the selection touches:

1. **Finds its bytes.** In an unsharded array, they are the object. In a sharded one, with `m` the
   `minishard_bits`: the first `16 × 2^m` bytes of the object are the **shard index**, for each
   minishard two little-endian `uint64`, the start and the end of its minishard index, relative to
   the end of the shard index. A minishard index, inflated if `minishard_index_encoding` is `gzip`,
   is `n` little-endian `uint64` three times: the chunks' ids, delta coded; their offsets, each
   relative to the end of the chunk before it (to the end of the shard index for the first); and
   their sizes. A chunk whose id is not in its minishard reads as the fill value. Its bytes are
   inflated if `data_encoding` is `gzip`.
2. **Takes off a content coding**, as [§6.3](#63-content-codings) says.
3. **Decodes the voxels** of a chunk of its **clipped** shape, `x = min(cx, sx − i × cx)` and so on,
   `i` its position on the grid:
   - `raw`: little-endian values, x fastest, then y, z and the channel. A raw chunk of the whole
     chunk size, from a writer that pads its edge chunks, is accepted too, cut back to the clipped
     shape.
   - `jpeg`, `png`, `jxl`: one image of width `x` and height `y × z`, its samples the channels, its
     rows the volume's in the same order.
   - `compressed_segmentation`: the stream the format defines, with a block grid of the clipped
     shape.
   - `compresso`, `crackle`: a stream of that format, its own header giving `x`, `y` and `z` and its
     voxels' width, x fastest.
   - `fpzip`: an fpzip stream of 4 dimensions, `x`, `y`, `z` and the channel, x fastest.
   - `zfpc`: a [zfpc](https://github.com/seung-lab/zfpc) stream of dimensions as for `fpzip`: a
     header of 23 bytes, whose byte 5's low 3 bits are the data type, 1 to 4 for `int32`, `int64`,
     `float32` and `float64`, whose 4 little-endian `uint32`s from byte 6 are the dimensions, and
     whose byte 22 has bit `a` set when dimension `a` is correlated; then a little-endian `uint64`,
     the offset of the first stream, and one the size of each stream; then the ZFP streams, each
     with its header, one per position along the dimensions not correlated, the first of them
     fastest.
   - `kempressed`: an fpzip stream of dimensions `x`, `y`, the channel and `z`, each value 2 more
     than the voxel's, as [cloud-volume](https://github.com/seung-lab/cloud-volume/blob/master/cloudvolume/chunks.py)
     writes it.

   An encoded shape or data type other than the clipped shape and the array's is an error.
4. **Fills the rest of the chunk** with the fill value, past the volume's end.

These encodings need decoders that only a reader of those chunks needs: the profile reads no chunk ([§11.1](#111-reading)), so a hierarchy is the same with or
without one.

A reader of one chunk of a shard makes at most three requests: the shard index, one minishard index
and the chunk. Chunks read together from a minishard may be one request when they lie near each
other in the shard.

### 6.3 Content codings

An unsharded chunk object may be coded as a whole, which its name may say and an HTTP header usually
does: a store of the format serves an object with `Content-Encoding: gzip` or `br`, and Neuroglancer
reads it through a browser that undoes the coding. The listing does not tell, and the profile reads
no chunk, so the decoder finds the coding from the bytes, one object at a time:

| the bytes | are |
|---|---|
| of a raw chunk's clipped or whole length, for `raw` | not coded |
| beginning `FF D8`, for `jpeg` | not coded |
| beginning `89 50 4E 47`, for `png` | not coded |
| whose first little-endian `uint32` is `num_channels`, for `compressed_segmentation` | not coded: the first of a stream's channel offsets |
| beginning `cpso`, for `compresso` | not coded |
| beginning `crkl`, for `crackle` | not coded |
| beginning `FF 0A` or `00 00 00 0C 4A 58 4C 20 0D 0A 87 0A`, for `jxl` | not coded: a codestream, or a container |
| beginning `fpy)`, for `fpzip` and `kempressed` | not coded |
| beginning `zfpc`, for `zfpc` | not coded |
| beginning `1F 8B` | gzip (RFC 1952) |
| beginning `28 B5 2F FD` | Zstandard (RFC 8878) |
| anything else | brotli (RFC 7932), which has no signature; bytes that do not decode are an error |

The order keeps a chunk that is not coded from being taken for one that is. A compressed stream
exactly as long as the raw chunk would be read as raw, which no compressor produces: a stream that
does not shrink its data grows it. A reader follows [spec/refkv.md §5.2](../../spec/refkv.md#52-reading-over-http)
to read such an object: a 206 whose total is the object's `size` pin gives the stored bytes.

## 7. Source metadata

<a id="type-precomputedinfo"></a>**`PrecomputedInfo`**, the root's source metadata:

| member | type | presence | value |
|---|---|---|---|
| `info` | object | required | the `info` document, every member, with its numbers as written |
| `not_presented` | array of [`PrecomputedNotPresented`](#type-precomputednotpresented) | optional | the scales [§3.3](#33-scales-that-are-not-presented) left out, in the order of `scales`; absent when there is none |

<a id="type-precomputednotpresented"></a>**`PrecomputedNotPresented`**:

| member | type | presence | value |
|---|---|---|---|
| `index` | integer | required | its index in `scales` |
| `reason` | string | required | the reason [§3.3](#33-scales-that-are-not-presented) gives |

<a id="type-precomputedscale"></a>**`PrecomputedScale`**, an array's source metadata, so that an
array copied out of the hierarchy still describes itself:

| member | type | presence | value |
|---|---|---|---|
| `index` | integer | required | the scale's index in `scales` |
| `scale` | object | required | the scale, every member |

### 7.1 The source metadata node

<a id="type-precomputedlisting"></a>**`PrecomputedListing`**, `refkv_source`'s source metadata
([§17](#17-the-sources-bytes)), present when one of its members is:

| member | type | presence | value |
|---|---|---|---|
| `empty` | array of string | optional | the keys of the objects of size 0, in ascending order of their UTF-8 bytes; present only when there is one |
| `ignored` | array of string | optional | the recorded ignored keys of [spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs), in ascending order of their UTF-8 bytes; present only when there is one |

Everything else the store holds is in its objects' bytes, which the hierarchy references under
`refkv_source/objects/` ([§8](#8-other-objects), [§17](#17-the-sources-bytes)).

## 8. Other objects

An **other object** is an object of the store whose size is not 0 and that is neither `info` nor a
chunk object of a presented scale ([§3.2](#32-chunk-objects)) nor a shard of one
([§4.3](#43-shards-as-zarr-chunks)): `provenance`, meshes, skeletons, segment properties, the objects
of a scale that is not presented, and anything else. Each, and `info`, has a reference
`refkv_source/objects/<k>` to the whole object, `<k>` its key escaped as
[§17](#17-the-sources-bytes) says. A chunk object or a shard of a
presented scale has none: its chunk's reference holds the whole object, after its literal position
([§6.1](#61-a-zarr-chunks-value)). No listed object is dropped: the key of an empty one is in
`refkv_source`'s member `empty` ([§7.1](#71-the-source-metadata-node)).

## 9. Example

[Harris15](https://neurodata.io/data/kharris15/) (`kharris15/oblique/em`, inspected 2026-11-03), a
raw `uint8` volume of 3 scales with chunks of 512 × 512 × 16, is unsharded and served with
`Content-Encoding: br`. The finest scale is `2.0_2.0_50.0`, of size 8192 × 8192 × 91, and has 550
chunk objects. The hierarchy has, among others:

```
zarr.json                               the root: its ome, and info in its source metadata
0/zarr.json                             shape [91, 8192, 8192], chunk shape [16, 512, 512]
0/c/5/0/0                               [0, 0, 5] as 3 uint32, then 2.0_2.0_50.0/0-512_0-512_80-91
2/zarr.json                             of 8.0_8.0_50.0, shape [91, 2048, 2048]
refkv_source/objects/info               the info document, whole
refkv_source/objects/provenance         the object, whole
```

The chunk at `0/c/5/0/0` is clipped along z: its stream inflates to 512 × 512 × 11 bytes, which the
codec places in the first 11 of 16 slices. The archive is 135 836 bytes for 766 chunks, and takes
1.4 s to write.

[BANC](http://banc.community) (`bates_phelps_kim_yang2025/banc/em`, inspected 2026-11-03) is JPEG in
shards, 7 scales in 87 767 objects. Its finest scale `8_8_45` has size 131072 × 147456 × 7010 and
chunks of 128 × 128 × 16. With `preshift_bits` 11, `minishard_bits` 2 and `shard_bits` 17, each shard
is a box of 32 × 16 × 16 chunks, so the array's chunk shape is `[256, 2048, 4096]`, and 64 512 of its
2^17 shard numbers have a box within the grid, each with its object. At the coarsest scale,
`512_512_45`, of size 2048 × 2304 × 7010 and `shard_bits` 5, the box is 16 × 32 × 16 chunks, and runs
past the 18 chunks the volume has along y: tensorstore gives that scale the same shape as its write
chunk, (2048, 2304, 256). The archive is 14 731 923 bytes for 690 million chunks, and took 23.6 s to
write. Reading a few chunks takes about a second, and the values equal
tensorstore's.

## 10. What the layout does not express, and what was weighed

*This section is informative.*

**Not expressed.** Encodings the codec has no decoder for are kept but not presented, as is a `jxl`
scale of 3 channels: cloud-volume, the writer these encodings have, writes 3 gray frames that its own
reader does not read back in order, and one RGB image is another layout of the same bytes, which a
reader that does not see the frames, as Neuroglancer's does not, would take for it. A scale whose
hash is `murmurhash3_x86_128`, whose shards are no boxes, is kept but not presented: all 8 sharded
volumes of the 13 surveyed (hemibrain, FAFB, FlyWire, H01, MICrONS and BANC among them, inspected
2026-11-03) have `identity`, and none wraps. A later layout could present such a scale with a
reference per chunk, read from every minishard index, at the cost below. Chunk sizes after the first
add no voxels, and meshes, skeletons and annotations stay objects, though a convention of their own
could present them.

**The alternatives to a reference per object.** At BANC's scale, the choices come to this:

| | references | requests to build | store | what a reader needs |
|---|---|---|---|---|
| a reference per chunk, from every minishard index | 690 million | at least 2 per shard (the shard index, then its minishard indexes), 175 000 | several gigabytes | `imagecodecs_jpeg`, but a clipped chunk still needs a codec |
| `sharding_indexed`, its index a literal per shard | 87 767, with 131 KiB of index each | the same | 11 GiB, and past the 65 519 bytes a payload may hold, so not allowed | a stock codec, but a clipped chunk still needs another |
| this layout | 87 767 | the listing, 88 requests | 15 MB | `refkv.precomputed` |

The cost of this layout is the codec. A reader without it opens the hierarchy and cannot decode a
chunk, where the first row would serve one for an unclipped chunk. The cost of a read is the
format's own: a reader finds a chunk through the shard's index, each read, where the first row has
the offset in the reference.

**Position in a literal, or a rectilinear grid.** A rectilinear grid would say a clipped chunk's
shape without a header. It breaks the consumers that
[docs/contributing/adding-a-format.md](../../docs/contributing/adding-a-format.md#3-decide-the-layout) lists, and does not give
a shard's position, which a chunk's id needs.

**Why not read a content coding from the header.** A profile that asked for each object's
`Content-Encoding` would make a request per chunk, which is what the layout is built to avoid, and
one object's header says nothing of the next's. The bytes say it, for no request.

# Part 2. The profile

## 11. Neuroglancer precomputed profile

**Choosing the profile.** A store whose root has the key `info`, and none of the keys
[spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs) tests first. Neuroglancer's `precomputed://`
and `|neuroglancer-precomputed:` spellings are not store URLs: give the URL they wrap, ending in `/`.

### 11.1 Reading

The profile lists the store ([spec/zarrify.md §1.5](../../spec/zarrify.md#15-listing-a-store)) and reads one
object, `info`, whole, in one request. It reads nothing else, however many chunks the volume has.

### 11.2 Rejection

These reject the input, in this order:

| check | message |
|---|---|
| the root has `info` | `not a Neuroglancer precomputed store: the root has no info` (the host's own message first, when the store was not named as precomputed) |
| `info` is at most the caller's limit `json_bytes`, 2^24 bytes unless it sets it ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)) | `budget: info: JSON document of S bytes exceeds 16777216 (limit "json_bytes")` |
| `info` is not empty | `info: invalid JSON: the document is empty` |
| `info` is JSON, by [spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents), nesting at most the caller's limit `json_depth` deep | `info: invalid JSON...`; past `json_depth`, `budget: info: JSON nests more than 256 deep (limit "json_depth")` |
| it is an object | `info is not a JSON object` |
| `@type` | `info: @type T is not a volume` |
| `data_type` | `info: data_type T is not supported` |
| `num_channels` | `info: num_channels N is not 1 to 65535 channels`; past `precomputed.max_channels`, `budget: info: num_channels N is not 1 to 65535 channels (limit "precomputed.max_channels")` |
| `type` | `info: type T is not a string` |
| `scales` | `info: scales is not a nonempty array` |

Nothing about a scale rejects the input ([§3.3](#33-scales-that-are-not-presented)). A store of a
volume with no scale it can present has a root with no `ome`, and all its objects are other objects.

### 11.3 Chunks and other objects

Every chunk object and shard of a presented scale has one reference, its chunk's, a `Concat` of
the literal position and the whole object ([§6.1](#61-a-zarr-chunks-value)); `info` and every
other object have one, at `refkv_source/objects/<k>`, the whole object alone
([§8](#8-other-objects)). Each range's source is a `url` source with a `size` pin, its
listed size. The url sources are one per object some reference uses, in the order of first use, the
references in ascending order of their keys' UTF-8 bytes, as for SAFE
([safe.md §8.8](../safe/spec.md#88-the-source-table)).
No other entry is a reference, and the output has no data sources.

### 11.4 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the store: what it found of the source, for a
projection to read with the IR. Its JSON Schema is
[precomputed/description.json](description.json). The parser describes no stored array
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)): the chunks are the listing's objects,
whose names [§3.2](#32-chunk-objects) and [§4.2](#42-a-shard-is-a-box-of-chunks) place. The
description holds none of an output's decisions: which scales are presented and why the others are
not ([§3.3](#33-scales-that-are-not-presented)), their order, each array's `zarr.json`
([§3.1](#31-the-array)), the image ([§5](#5-the-image)), the source metadata
([§7](#7-source-metadata)) and which objects are chunks ([§8](#8-other-objects)) are the
projection's, which makes them from the description and the listing. It is a JSON object with these
members:

| member | value |
|---|---|
| `info` | the `info` document as parsed, as text (its integers and strings as written, its members in order), which passed [§11.2](#112-rejection)'s checks |
| `documents` | the keys of the documents the IR holds: `["info"]` |
| `ignored` | the keys the listing ignored, where there are any |

### 11.5 Summary

The summary line holds `arrays` (presented scales), `notPresented`, `sharded` (the arrays with
shards), `chunks` (the references to chunk objects and shards), `emptyChunks`, `objects` and
`otherObjects`, then the store run's counts.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 12. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares this
convention, in an output refkv's profiles write. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): every
array does ([§3.1](#31-the-array)). A node that declares it has, in its attributes, the members
of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on any other node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "precomputed", "version": N, "source": {"url": "<U>"}, "precomputed": S}
```

and on any other node `{"precomputed": S}`. `N` is the convention's version, and `S` is the
node's **source metadata**, an object whose content [§7](#7-source-metadata) specifies: what the
store's `info` and listing hold for that node, copied as [§16](#16-source-metadata-as-json) says.

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"precomputed"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"precomputed"` | [`PrecomputedInfo`](#type-precomputedinfo) | required | `S`, the root's source metadata, which always has the member `info` |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"precomputed"` | [`PrecomputedScale`](#type-precomputedscale) or [`PrecomputedListing`](#type-precomputedlisting) | required | `S`, the node's source metadata, which has at least one member: an array's is a `PrecomputedScale`, `refkv_source`'s a `PrecomputedListing` |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the store, ending in `/` |

It has no `size`, which only a file input has: the input is a store ([§17](#17-the-sources-bytes)).

There are no other members. The property holds no time and nothing about the program that
made the hierarchy, so that two conforming producers make equivalent
hierarchies from the same source. A separate convention records the program, on the root
only: [spec/provenance.md](../../spec/provenance.md), whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else; that layout is what a producer of the
convention writes. A reader ignores the members it does not know, and the convention's JSON Schema
accepts them without checking them.

**The source metadata node.** The group `refkv_source`, a child of the root, is the source
metadata node. It declares the convention, with its own source metadata, when it has any
([§7.1](#71-the-source-metadata-node)). OME-NGFF readers ignore it. Producers SHOULD store its
documents so that a reader fetches them only when it opens the node (refkv writes them with the
chunks, not with the documents read when an archive is opened). The node's `zarr.json` exists
only when it has source metadata (the store's `empty` and `ignored` keys,
[§17](#17-the-sources-bytes)). The references to the source's bytes are under it too, as keys
that are not nodes ([§17](#17-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§14](#14-images)) | the image, the root ([§5](#5-the-image)) |
| `zarr_conventions` | [`Declaration`](#type-declaration) | nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 13. Arrays

Every array's `zarr.json` is the JSON object below, a scale's
[`PrecomputedArray`](#type-precomputedarray) ([§3.1](#31-the-array)):

```json
{
  "zarr_format": 3,
  "node_type": "array",
  "shape": [...],
  "data_type": "...",
  "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [...]}},
  "chunk_key_encoding": {"name": "default", "configuration": {"separator": "/"}},
  "fill_value": 0,
  "codecs": [{"name": "refkv.precomputed", "configuration": X}],
  "dimension_names": [...],
  "attributes": {...}
}
```

with no other members. Chunk keys are `<array path>/c/<i0>/<i1>/...`. A chunk whose data the
store does not contain has no entry (it reads as the fill value). A chunk is one chunk object or a
whole shard ([§3.1](#31-the-array), [§4.3](#43-shards-as-zarr-chunks)).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, which the convention gives ([§2](#2-the-info-document)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | `0` |
| `codecs` | array of object | required | `[{"name": "refkv.precomputed", "configuration": X}]` ([§6](#6-the-codec-refkvprecomputed)) |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | a [`Declaration`](#type-declaration), with the array's source metadata ([§12](#12-attributes)) |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json` (the image's is the
root's [`PrecomputedRoot`](#type-precomputedroot), [§14](#14-images)):

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `{}`, or the members the convention gives: a [`Declaration`](#type-declaration) when the group declares the convention ([§12](#12-attributes)) |

`PrecomputedArray` names the members it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape,
`fill_value`, `codecs`, `dimension_names` and `attributes`); the members it does not name are as
here.

**Axes.** The image's axes are a subsequence of `t, c, z, y, x`, in that order: `c` (channel),
`z`, `y`, `x` (space). `z`, `y` and `x` are always present; `c` is present when `num_channels` is
more than 1 ([§3.1](#31-the-array)). There is no `t`.

**Codec names.** Every codec the convention names is one that a reader of Zarr v3 finds by its
name: here refkv's own, which are named `refkv.<codec>`. This table lists them, one row per codec,
by name:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `refkv.precomputed` | refkv | refkv | [§6](#6-the-codec-refkvprecomputed) |

refkv names a codec of its own only where no codec of zarr-python, imagecodecs-zarr or the
zarr-extensions registry decodes the chunks as the convention says: the format's edge chunks are
clipped, its JPEG chunks hold a volume as one image, and a shard's chunks are found through an
index no Zarr sharding codec reads ([§6](#6-the-codec-refkvprecomputed)). refkv's Python package
provides its own codecs to zarr-python through the `zarr.codecs` entry points.

## 14. Images

The image is the root group: its `zarr.json` is a [`PrecomputedRoot`](#type-precomputedroot),
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M, ...}}`, where `M` is the
OME-NGFF 0.5 object below, when any scale is presented ([§5](#5-the-image)). The image's other
attributes are those of [§12](#12-attributes) (the convention's declaration and property), and no
other member is allowed. `M` is:

```json
{
  "version": "0.5",
  "multiscales": [{
    "axes": [{"name": "z", "type": "space", "unit": "nanometer"}, ...],
    "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [...]}, {"type": "translation", "translation": [...]}]}, ...]
  }]
}
```

Its types, from the image's `ome` down:

<a id="type-omeimage"></a>**`OmeImage`**, `M`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`Multiscale`](#type-multiscale) | required | one multiscale |
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`, when `info`'s `type` is `"image"` ([§5](#5-the-image)) |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's arrays, in their order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | the pyramid levels, full resolution first |

It has no `name`: the convention gives none.

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"c"`, `"z"`, `"y"` or `"x"` (**Axes**, [§13](#13-arrays)) |
| `type` | string | required | `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | `"nanometer"` ([§15](#15-units)) for `z`, `y` and `x`; absent for `c` |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"`, `"1"`, ... in order |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), followed by a [`Translation`](#type-translation) ([§5](#5-the-image)) |

<a id="type-scale"></a>**`Scale`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"scale"` |
| `scale` | array of number | required | one number per axis |

<a id="type-translation"></a>**`Translation`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"translation"` |
| `translation` | array of number | required | one number per axis ([§15](#15-units), **Translations**) |

<a id="type-omero"></a>**`Omero`**:

| member | type | presence | value |
|---|---|---|---|
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per channel, as [§5](#5-the-image) gives them |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name: its index ([§5](#5-the-image)) |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present for an integer `data_type` ([§5](#5-the-image)) |

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

## 15. Units

The image's spatial axes have the OME-NGFF unit `nanometer`, the unit of the format's
`resolution` ([§5](#5-the-image)); no unit symbol is read from the source, and no length is
converted.

**Translations.** The convention places each level in space ([§5](#5-the-image)): its translation
is 0 for every axis it does not name, `c` among them.

## 16. Source metadata as JSON

The convention's source metadata is copied from the store's `info` document
([§7](#7-source-metadata)), and from its listing ([§7.1](#71-the-source-metadata-node)), not
translated from the source's bytes. Members copied from a JSON document of the source are copied
as JSON values, not translated: their numbers are read as
[spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents) says. A number written as an integer (no
fraction or exponent) is copied exactly, every digit, even beyond 2^53 − 1, and written back so;
any other number is its binary64 value. Where the convention uses a number in the layout, it uses
the binary64 value.

The order of an object's members is not significant: producers compare JSON values
([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)), numbers by their values (an
integer exactly, every digit), strings by their characters, and a JavaScript producer cannot keep
integer-like names in place.

An integer past 2^53 − 1 in magnitude has more digits than a binary64
value holds, so a consumer that needs its exact value parses integers as
big integers. In JavaScript, `JSON.parse` with a reviver that turns into a
`BigInt` only a number whose source text (`context.source`) matches
`^-?(0|[1-9][0-9]*)$` and that lies outside −(2^53 − 1) to 2^53 − 1 (any
other number, one with a fraction or an exponent among them, stays a
binary64); an engine whose `JSON.parse` gives a reviver no source text needs
a lossless JSON parser instead. Python's `json` module reads every integer
exactly.

## 17. The source's bytes

The convention's hierarchy references the bytes it was made from, and records nothing of how a
producer read them: no structure of the source beyond what the convention presents. A reader that
wants a value the hierarchy does not present reads it from those bytes, by the format's own
specification. The input is a store ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input),
[§1.4](../../spec/zarrify.md#14-store-inputs)). Every object whose size `s` is not 0, and that no other
entry of the hierarchy references whole (by a range of that object from 0, of `s` bytes, as a
chunk object's or a shard's entry does after its literal position, [§6.1](#61-a-zarr-chunks-value)),
is the entry `refkv_source/objects/<k>`, `k` its key escaped (below), a reference whose single
range is the whole object. The keys of the objects of size 0 are the member `empty` of
`refkv_source`'s source metadata ([§12](#12-attributes)), and the keys the listing ignores and
records ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) its member `ignored`, each in
ascending order of their UTF-8 bytes, and each present only when it is not empty. So every object
of the store is referenced whole, in one range, by an entry, or named in `empty`, and the listing
is recovered from the hierarchy.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node ([§12](#12-attributes)), present when it has source metadata: at least its `empty` or `ignored` member |
| `refkv_source/objects/<k>` | object | the reference `(i, 0, s)`, `i` the object's source | an object of the store that no other entry references whole, and whose size `s` is not 0 |

**Escaping.** A last segment that a Zarr reader would take for a node's document does not end a
key under `refkv_source/objects/`: when the last segment of `k` is `zarr.json`, `.zarray` or
`.zgroup` followed by any number (zero included) of `~`, one `~` is appended to it. So
`zarr.json` is kept at `refkv_source/objects/zarr.json~`, `a/.zgroup` at
`refkv_source/objects/a/.zgroup~`, and `zarr.json~` at `refkv_source/objects/zarr.json~~`. The
escape is one to one: a key whose last segment is one of these names followed by at least one
`~` is the object's key with one `~` removed, and every other key is the object's. No Zarr v3 or
Zarr v2 reader then opens a node under `refkv_source/objects/`.

**Checking the source** (informative). The source an archive references may change after it is made:
an object of the store replaced. The source table pins each of these references' sources
([spec/refkv.md §5.1](../../spec/refkv.md#51-pins)) with its object's size alone ([spec/zarrify.md
§1.4](../../spec/zarrify.md#14-store-inputs)). A reader that reads any range of one, a chunk's or this
entry's, fails rather than return the bytes of an object whose pin no longer holds; but a size pin
does not tell apart two objects of one size. **An object pinned by its size alone and replaced by
another of the same size is detected only in an archive made with checksums** ([spec/zarrify.md
§1.2](../../spec/zarrify.md#12-input), **Checksums**), which carries the CRC-32C of each referenced range,
each `refkv_source/objects/<k>`'s among them: reading that entry whole checks the whole object
against the bytes the archive was made from, which a size pin does not. To detect such a
replacement, make the archive with checksums.

These entries are references, not nodes. A node of the presented hierarchy at `refkv_source` or
below it rejects the input; the convention's nodes, the root and its arrays at `<n>`
([§5](#5-the-image)), are never there.
