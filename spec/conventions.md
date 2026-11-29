# refkv's Zarr conventions

A Zarr hierarchy made from a source in another format (a TIFF, an ND2 file, an
N5 store, ...) looks like any other Zarr hierarchy. These conventions make
it describe itself: which source it presents, which format that source is
in, and everything the source's own header or metadata says. There is one
convention per source format, each specified in `zarrify/<format>.md` next to
its JSON Schema `zarrify/<format>/schema.json`. Its changes are in [zarrify/changes/conventions/](zarrify/changes/conventions/), one file per change.

<!-- profiles:conventions-table -->
The table is rendered from the registry, [zarrify/profiles/](zarrify/profiles/), when the documentation site is built: see it on [the site](https://d-v-b.github.io/refkv/spec/conventions.html).
<!-- /profiles -->

A format's convention specifies the hierarchy's whole **Zarr layout**: which
groups and arrays it has and where, each array's metadata (shape, data
type, chunk grid, codecs, dimension names), the OME-NGFF metadata, and the
attributes under the convention's key, including the translation of the
source's header into JSON. It says what each chunk holds in terms of the
source (for example, "the chunk at `0/c/t/0/z/0/0` is frame `f`"), but not
how a store produces those bytes. refkv produces these hierarchies as
reference stores whose chunks are byte ranges of the source; that is
specified separately, in [spec/zarrify.md](zarrify.md) and its
profiles, which refer to these conventions for the layout.

Every convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the
   information of the source: its data, its metadata, and every other value
   it holds, whether or not the layout uses it. The hierarchy references the
   source's bytes, whole ([§8](#8-the-sources-bytes)), so what the layout
   does not present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well:
   - Small typed metadata is JSON, in attributes.
   - Metadata that is large, or that grows with the data, is in arrays
     ([§7](#7-source-values-as-arrays)), or on the source metadata node ([§2](#2-attributes)), which a reader only opens
     when it wants it.
   - Values are referenced where the source holds them. They are copied
     only when they are scattered or must be reordered.

This document holds what every convention shares. The key words MUST, MUST
NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in RFC
2119. Numbers follow [spec/zarrify.md §1.3](zarrify.md#13-arithmetic)
(IEEE 754 binary64, correctly rounded).

## 1. Conventions

Each convention follows the [Zarr conventions
framework](https://github.com/zarr-conventions/zarr-conventions-spec).

**Versions.** Each convention has a **version**, an integer stated in its
document's header.

- **Until refkv 1.0**, every convention is at version **0**, in the 0.x
  releases too. Version 0 promises nothing: any change may change a layout; a
  convention's document records its changes.
- **At refkv 1.0**, every convention becomes version 1, tagged
  `zarrify-<p>-v1` in the refkv repository. From then on a convention's
  version increases by 1 whenever the layout it specifies, or the reference
  store that refkv's profile for that format specifies, changes for some
  source, including whether the source is accepted (a **breaking change**);
  an editorial change, or a change to another format, leaves it as it is.
  Version `N` of the convention for format `p` is tagged
  `zarrify-<p>-v<N>`.
- A reader that relies on a convention MUST reject a hierarchy whose
  version it does not know, as each convention's JSON Schema does.

**The convention metadata object.** Format `p` at version `N` is declared by
the Convention Metadata Object (CMO)

```json
{
  "uuid": "<the UUID above>",
  "schema_url": "https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-<p>-v<N>/spec/zarrify/<p>/schema.json",
  "spec_url": "https://github.com/d-v-b/refkv/blob/zarrify-<p>-v<N>/spec/zarrify/<p>.md",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a <T> source zarrified by refkv, and the source's metadata"
}
```

with no other members. At version 0, which has no tag, the URLs are instead the documentation
site's names for the convention, which follow the development branch:
`https://d-v-b.github.io/refkv/conventions/<p>/schema.json` and
`https://d-v-b.github.io/refkv/conventions/<p>/`. They name the convention, not a file of the
repository: the site MUST serve them (the schema, and the document's page or a redirect to it)
wherever the files live, and its build fails when it does not; a tag's files never change. So
no CMO's URLs break. `T` is the format's title, the `title` of its
entry in the profile registry ([zarrify/profiles/](zarrify/profiles/)`<p>.json`: `TIFF`,
`Zarr v2`, `Sentinel-2 SAFE`, ...). The UUID is the same for every version; the version is in
the URLs. All conventions nest their property under one key, `refkv_zarrified`, which is
also their `name`: the framework asks a nesting convention's `name` to be
its key, and a key without a colon is not mistaken for a namespace prefix.

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO ([§11.5](#115-layout-tables) says how to read this and the
other type tables):

| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | the convention's UUID, from the table above |
| `schema_url` | string | required | the URL of `zarrify/<p>/schema.json` at the tag `zarrify-<p>-v<N>` (at version 0, on the documentation site) |
| `spec_url` | string | required | the URL of `zarrify/<p>.md` at the same tag (at version 0, its page on the documentation site) |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a <T> source zarrified by refkv, and the source's metadata"`, `T` the format's title |

## 2. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`)
always declares its format's convention, in an output refkv's profiles write. In an output a
plugin wrote ([spec/layout.md](layout.md)) the root is the plugin's, and a declaration a node of
it holds, one kept from the base among them, is the plugin's claim, which refkv neither checks nor
vouches for. Any other node declares it when,
and only when, the node has source metadata (below). A node that declares
it has, in its attributes, the members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the format's CMO; for the SAFE convention, `C` followed by the CMOs of the GeoZarr conventions the node uses |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on any other node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "<p>", "version": N, "source": {"url": "<U>"}, "<p>": S}
```

and on any other node `{"<p>": S}`. `p` and `N` are the format and its convention's version,
and `S` is the node's **source metadata**, an object whose content the format's convention
specifies (its "Source metadata" section): what the source's header or metadata holds for that
node, translated by [§6](#6-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `p`, the format |
| `version` | integer | required | `N`, the version of the format's convention |
| `source` | [`Source`](#type-source) | required | the source |
| `layouts` | object of string | optional | present only when the archive also holds the source under another layout ([§9](#9-dataset-layouts)), after `source`: its keys name the layouts (`"dataset"`) and its values are the paths of their nodes below the root, without a trailing `/` |
| `"<p>"` | object | optional | `S`, the root's source metadata; present only when `S` has at least one member |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"<p>"` | object | required | `S`, the node's source metadata, which has at least one member |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the source: of the file for a file, and of the store, ending in `/`, for a store |
| `size` | integer | optional | `Z`, the file's size in bytes, after `url`: present for a file input ([spec/zarrify.md §1.2](zarrify.md#12-input)), and for no store or file read as a store ([§8](#8-the-sources-bytes)) |

There are no other members. The property holds no time and nothing about the program that
made the hierarchy, so that two conforming producers make equivalent
hierarchies from the same source. A separate convention records the program, on the root
only: [spec/provenance.md](provenance.md), whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where a format's layout says the
node's attributes are a `Declaration` and nothing else; that layout is what a producer of the
format writes. A reader ignores the members it does not know, and each convention's JSON Schema
accepts them without checking them.

**The source metadata node.** A file format's metadata that grows with the
data (one item per frame, plane or channel), and the source's values kept as
arrays ([§7](#7-source-values-as-arrays)), are on the group `refkv_source`, a child of the root. It declares
the convention, with its own source metadata, when it has any, and holds the
arrays at paths the format's convention gives. OME-NGFF readers ignore it.
Producers SHOULD store its documents so that a reader fetches them only when
it opens the node (refkv writes them with the chunks, not with the documents
read when an archive is opened). The node's `zarr.json`
exists only when it has source metadata or arrays (a store's `empty` and `ignored` keys among
them, [§8](#8-the-sources-bytes)). The references to the source's bytes are under it too, as
keys that are not nodes ([§8](#8-the-sources-bytes)). A FLAC file's pictures, source values
kept as arrays, are outside it, under the root's `pictures` ([flac §4.2](zarrify/flac.md#42-the-pictures)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only
members that the hierarchy's target formats define, where the format's
convention places them:

| member | defined by | on |
|---|---|---|
| `ome` | OME-NGFF 0.5 ([§4](#4-images)) | images, a collection's root and `OME` group, and the OME-Zarr convention's other OME groups (its labels groups, plates and wells) |
| `proj:code`, `proj:wkt2`, `spatial:*`, `multiscales` | the GeoZarr members of the zarr-conventions `proj`, `spatial` and `multiscales` conventions | nodes of the SAFE convention and [a GRIB hierarchy's grid groups](zarrify/grib.md#4-georeferencing), which list their CMOs in `zarr_conventions`, after the format's own on a node that declares the convention |
| the CF attributes | [§9](#9-dataset-layouts) | a dataset layout's variables, and [a GRIB hierarchy's variables and coordinates](zarrify/grib.md#3-the-hierarchy), with the `GRIB_<key>` numbers that identify a variable, and [a GRIB grid group of template 3.101](zarrify/grib.md#4-georeferencing), the `GRIB_<key>` numbers that name its grid |
| `zarr_conventions` | [`Declaration`](#type-declaration) | nodes that declare the convention, and nodes that hold the GeoZarr members above |

Everything
taken from the source goes under the key, on the node it belongs to,
including attributes a source store had (and the conventions they
declare), so it can neither collide with nor masquerade as the target
formats' metadata. A source that is itself such a hierarchy therefore
nests its own record. The HDF5 and Zarr v3 conventions depart from this: a node's attributes are
the source's own, beside the key ([hdf5 §2.1](zarrify/hdf5.md#21-declaration-and-attributes),
[zarr3 §4](zarrify/zarr3.md#4-source-metadata)).

## 3. Arrays

Unless the format's convention says otherwise, every array's `zarr.json` is the JSON object
below. The conventions that say otherwise:

| convention | its arrays |
|---|---|
| N5, Zarr v2, Zarr v3, OME-Zarr (the store conventions) | are defined by the convention itself; Zarr v3's are the store's own, every codec, data type, fill value and chunk grid passed through ([zarr3 §3](zarrify/zarr3.md#3-arrays)) |
| Neuroglancer precomputed | have the codec `refkv.precomputed`, a chunk being one chunk object or a whole shard ([precomputed §3.1](zarrify/precomputed.md#31-the-array)) |
| CZI | have, for clipped levels, the zarr-extensions `rectilinear` chunk grid, and may have the codecs `imagecodecs_jpegxr` and `numcodecs.shuffle` |
| NDPI | have, for JPEG XR levels, the codec `imagecodecs_jpegxr` |
| TIFF | have, for a level whose short last strip cannot be padded, the `rectilinear` chunk grid ([tiff §4.5](zarrify/tiff.md#45-strips)) |
| QPTIFF | have, for LZW tiles and strips, the codec `refkv.tiff_lzw` ([qptiff §4.1](zarrify/qptiff.md#41-data-types-and-codecs)) |
| MP3, MP4, FLAC | have the codec `refkv.stream` of [§10](#10-coded-streams), and dimension names of their own |
| MP4 | have, for video planes whose chunks differ in length, the `rectilinear` chunk grid; a track's `time` array has the `gzip` codec; a Motion JPEG track's `pictures` have the codec `imagecodecs_jpeg`, each chunk one picture along a first dimension of 1 |
| FLAC | is sharded, as [spec/zarrify.md §2.1](zarrify.md#21-virtual-shards) says |
| NRRD | has, when gzip-encoded, the `gzip` codec, which compresses it |
| FITS | have, for tile-compressed images, the codec `refkv.fits_tiles` ([fits §3.3](zarrify/fits.md#33-tile-compressed-images)) |
| GRIB | are defined by the convention itself ([grib §3](zarrify/grib.md#3-the-hierarchy)): a variable has the codec `refkv.grib` and a `float64` coordinate the `gzip` codec, both with the fill value `"NaN"` |
| HDF5 | are defined by the convention itself ([hdf5 §3](zarrify/hdf5.md#3-datasets)), with the dataset's own chunks and filters, and `vlen-utf8` for strings |
| NPY, safetensors | have the data type's zero as their fill value; NPY's, for a deflated `.npz` member, the codec `refkv.skip` (which a compressed FITS file's arrays use too, [fits §2.1](zarrify/fits.md#21-a-compressed-file)); safetensors', for a data type of fewer than 8 bits, the codec `packbits` (zarr-extensions' bit packing, not TIFF's PackBits) |
| VSI | have, for a pyramid's levels, the background's first sample as their fill value ([vsi §4.1](zarrify/vsi.md#41-the-pyramid)) |

The object:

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

with no other members. Chunk keys are `<array path>/c/<i0>/<i1>/...`. A chunk
whose data the file does not contain has no entry (it reads as the fill
value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, which the format's convention gives |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis (or, where the table above says so, the `rectilinear` grid the format's document gives) |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | `0`, unless the table above says otherwise |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (**Axes**, below) |
| `attributes` | object | required | `{}`, unless the format's convention gives the array attributes: a [`Declaration`](#type-declaration) when the array has source metadata ([§2](#2-attributes), [§7](#7-source-values-as-arrays)), CF attributes ([§9](#9-dataset-layouts)) |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json` (an image's is an
[`ImageGroup`](#type-imagegroup), [§4](#4-images)):

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `{}`, or the members the format's convention gives: a [`Declaration`](#type-declaration) when the group declares the convention ([§2](#2-attributes)) |

A format's document names its arrays' types after this one, by the members it gives
(`shape`, `data_type`, `chunk_grid`'s chunk shape, `fill_value`, `codecs`, `dimension_names`
and `attributes`); the members it does not name are as here.

**Axes.** An image's axes are a subsequence of `t, c, z, y, x`, in that
order: `t` (time), `c` (channel), `z`, `y`, `x` (space). `y` and `x` are
always present; the format's convention says when the others are.

**Codecs.** `codecs` is built from these, in the order of their step: at most one codec
of each step, and always one of step 3.

| step | codec | when |
|---|---|---|
| 1 | `{"name": "transpose", "configuration": {"order": [...]}}` | a chunk's bytes hold the channel axis last ("interleaved"). `order` lists the array's axis indices in stored order: every axis except `c` in array order, then `c` |
| 2 | `{"name": "imagecodecs_delta", "configuration": {"axis": a, "dist": 1}}` | the chunk's bytes hold an integer data type's values as differences along `x` (**Delta**, below). `a` is the index of `x` in stored order: the last axis, or the one before last when `codecs` has `transpose` |
| 3 | `{"name": "bytes"}` (no `configuration`) | a 1-byte data type |
| 3 | `{"name": "bytes", "configuration": {"endian": "little"}}`, or `"big"` | a larger data type |
| 3 | `{"name": "imagecodecs_floatpred", "configuration": {"axis": a, "dist": 1}}` | the chunk's bytes hold a float data type's values through TIFF's floating-point predictor (**Floatpred**, below). `a` is as for `imagecodecs_delta` |
| 3 | `{"name": "imagecodecs_jpeg2k"}` | JPEG 2000: one codestream per chunk, decoding to the chunk's `[y, x]`, or, when interleaved, to `[y, x, c]`, after which `transpose` applies |
| 3 | `{"name": "imagecodecs_jpeg"}` | JPEG: one complete JPEG stream per chunk, ISO/IEC 10918-1 with the JFIF/Adobe color conventions, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 |
| 3 | `{"name": "imagecodecs_ljpeg"}` | lossless JPEG: one complete JPEG stream per chunk, ISO/IEC 10918-1's lossless process (SOF3, predictors 1 to 7), its samples stored without a color transform, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 |
| 3 | `{"name": "imagecodecs_png"}` | PNG: one complete PNG file per chunk, of `uint8` or `uint16`, its samples as the file says, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 |
| 3 | `{"name": "imagecodecs_bmp"}` | BMP: one complete BMP file per chunk, of `uint8`, its rows and samples as the file says (bottom up, blue first), decoding to the chunk's `[y, x]`, or to `[y, x, c]` red first, like JPEG 2000 |
| 3 | `{"name": "imagecodecs_lerc"}` | LERC: one stream per chunk, in Deflate or zstd or not, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 |
| 3 | `{"name": "imagecodecs_webp", "configuration": {"hasalpha": h}}` | WebP: one stream per chunk, decoding to the chunk's `[y, x, c]` of 4 samples when `h` and 3 otherwise |
| 3 | `{"name": "imagecodecs_jpegxl"}` | JPEG XL: one stream per chunk, decoding to the chunk's `[y, x]` or `[y, x, c]` like JPEG 2000 |
| 3 | `{"name": "imagecodecs_packints", "configuration": {"bitspersample": b, "runlen": n}}` | samples of `b` bits, most significant first, in rows of `n` samples each starting on a whole byte, into the data type |
| 3 | `{"name": "imagecodecs_ccittfax4"}` | CCITT Group 4 (ITU-T T.6): one stream per chunk, decoding to the chunk's `[y, x]`, a coded black run 1 and a white one 0 |
| 3 | `{"name": "imagecodecs_eer", "configuration": {"shape": [h, w], "skipbits": s, "horzbits": a, "vertbits": b}}` | Electron Event Representation: one frame per chunk, of that shape, decoding to one bit a pixel |
| 4 | `{"name": "imagecodecs_packbits"}` | the bytes are TIFF PackBits streams ([tiff §4.3](zarrify/tiff.md#43-data-types-and-codecs)), run-length coded, unlike the zarr-extensions' `packbits` |
| 4 | `{"name": "numcodecs.zlib", "configuration": {"level": 1}}` | the bytes are zlib streams (RFC 1950) |
| 4 | `{"name": "imagecodecs_lzw"}` | the bytes are TIFF LZW streams (TIFF 6.0 §13: codes packed most significant bit first, with the "early change"), each decoding whole to exactly the chunk's bytes |
| 4 | `{"name": "zstd", "configuration": {"level": 0, "checksum": false}}` | the bytes are Zstandard frames |
| 4 | `{"name": "imagecodecs_lzma"}` | the bytes are xz streams |

**Codec names.** Every codec a convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own (and its names for numcodecs' codecs), imagecodecs-zarr's, the
zarr-extensions registry's, or refkv's own, which are named `refkv.<codec>`. This table lists them,
one row per codec, by name; `spec/tools/test_codecs.py` checks that it names every codec the Rust
core writes:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `blosc` | zarr-python | zarr-python |  |
| `bytes` | zarr-python | zarr-python |  |
| `crc32c` | zarr-python | zarr-python |  |
| `gzip` | zarr-python | zarr-python |  |
| `imagecodecs_bmp` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_ccittfax4` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_delta` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_dicomrle` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_eer` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_floatpred` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_htj2k` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpeg` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpeg2k` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpegls` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpegxl` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_jpegxr` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_lerc` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_ljpeg` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_lz4h5` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_lzf` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_lzma` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_lzw` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_packbits` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_packints` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_png` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_webp` | imagecodecs-zarr | imagecodecs-zarr |  |
| `n5_default` | zarr-extensions | refkv |  |
| `numcodecs.bz2` | zarr-python | zarr-python |  |
| `numcodecs.delta` | zarr-python | zarr-python |  |
| `numcodecs.fixedscaleoffset` | zarr-python | zarr-python |  |
| `numcodecs.lz4` | zarr-python | zarr-python |  |
| `numcodecs.lzma` | zarr-python | zarr-python |  |
| `numcodecs.quantize` | zarr-python | zarr-python |  |
| `numcodecs.shuffle` | zarr-python | zarr-python |  |
| `numcodecs.zlib` | zarr-python | zarr-python |  |
| `packbits` | zarr-extensions | refkv |  |
| `refkv.fits_tiles` | refkv | refkv | [fits §3.3](zarrify/fits.md#33-tile-compressed-images) |
| `refkv.grib` | refkv | refkv | [grib §3.4](zarrify/grib.md#34-the-codec-refkvgrib) |
| `refkv.h5_bitshuffle` | refkv | refkv | [hdf5 §3.4](zarrify/hdf5.md#34-the-codec-refkvh5_bitshuffle) |
| `refkv.precomputed` | refkv | refkv | [precomputed §6](zarrify/precomputed.md#6-the-codec-refkvprecomputed) |
| `refkv.skip` | refkv | refkv | [npy §4.4](zarrify/npy.md#44-the-refkvskip-codec) |
| `refkv.stream` | refkv | refkv | [§10](#10-coded-streams) |
| `refkv.tiff_lzw` | refkv | refkv | [qptiff §4.1](zarrify/qptiff.md#41-data-types-and-codecs) |
| `sharding_indexed` | zarr-python | zarr-python |  |
| `transpose` | zarr-python | zarr-python |  |
| `vlen-utf8` | zarr-python | zarr-python |  |
| `zstd` | zarr-python | zarr-python |  |

refkv names a codec of its own only where none of the others decodes the chunks as the convention says (QPTIFF's
LZW streams can run past their tile, which `imagecodecs_lzw` does not allow; no codec of the
others drops the NPY header a deflated `.npz` member inflates to). refkv's Python
package provides its own codecs to zarr-python through the `zarr.codecs` entry points, and the
`images` extra installs imagecodecs-zarr.

**Delta.** `imagecodecs_delta` is an array-to-array codec, so in decoding it applies to the
array `bytes` gives, in stored order, before `transpose` reorders it. It replaces each value by
the sum of it and every value before it along axis `axis`, the other indices fixed (with `dist`
1, a cumulative sum), in the data type's integer arithmetic: modulo 2^bits, as two's complement
for `int`. It undoes TIFF's horizontal differencing (Predictor 2, [tiff
§4.3](zarrify/tiff.md#43-data-types-and-codecs)), which starts again at each row of a tile or
strip, and differences each of a pixel's interleaved samples with the same sample of the pixel
before: the samples are an axis of their own, so a sum along `x` runs over each apart. It
decodes as `imagecodecs.delta_decode(chunk, axis=axis, dist=1)` does. (zarr-python's
`numcodecs.delta`, numcodecs' `Delta`, differences the chunk flattened, across its rows and
samples, so it does not undo a horizontal predictor.)

**Floatpred.** `imagecodecs_floatpred` is an array-to-bytes codec, in the place of `bytes`, so in
decoding it gives the array `transpose` then reorders. It undoes TIFF's floating-point predictor
(Predictor 3, [tiff §4.3](zarrify/tiff.md#43-data-types-and-codecs)). Each row along axis `axis`
holds the most significant bytes of its values, then their next bytes and so on, whatever the
byte order, each byte stored less the byte one sample before it, modulo 256. A chunk with an axis
after `axis` has that axis's length of samples a pixel, and the step is that length. It decodes as
`imagecodecs.floatpred_decode(chunk, axis=axis, dist=1)` does, to values in the platform's byte order
(a `dist` of the sample count is not what interleaved samples need, and imagecodecs refuses one of
3).

JPEG 2000 decoding follows OpenJPEG, as imagecodecs does: a 3-component codestream whose
first component is at full resolution and whose other two are subsampled holds YCbCr, and
decodes to RGB (as in Aperio's compression 33003).

## 4. Images

An image is a group whose `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": {"ome": M}}`, where `M`
is the OME-NGFF 0.5 object below. The image's other
attributes are those of [§2](#2-attributes) (the convention's declaration and property), and
no other member is allowed. `M` is:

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
| `attributes` | object | required | `ome`, an [`OmeImage`](#type-omeimage), and, when the image declares the convention, the members of a [`Declaration`](#type-declaration) |

<a id="type-omeimage"></a>**`OmeImage`**, `M`:

| member | type | presence | value |
|---|---|---|---|
| `version` | string | required | `"0.5"` |
| `multiscales` | array of [`Multiscale`](#type-multiscale) | required | one multiscale |
| `omero` | [`Omero`](#type-omero) | optional | next to `multiscales`, only where the format's convention says so |

<a id="type-multiscale"></a>**`Multiscale`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | optional | present only when the format's convention gives one |
| `axes` | array of [`Axis`](#type-axis) | required | one per axis of the image's arrays, in their order |
| `datasets` | array of [`Dataset`](#type-dataset) | required | the pyramid levels, full resolution first |

<a id="type-axis"></a>**`Axis`**:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | `"t"`, `"c"`, `"z"`, `"y"` or `"x"` (**Axes**, [§3](#3-arrays)) |
| `type` | string | required | `"time"` for `t`, `"channel"` for `c`, `"space"` for the others |
| `unit` | string | optional | an OME-NGFF unit ([§5](#5-units)), only when the format's convention gives one |

<a id="type-dataset"></a>**`Dataset`**, a level:

| member | type | presence | value |
|---|---|---|---|
| `path` | string | required | the level's array, `"0"`, `"1"`, ... in order |
| `coordinateTransformations` | array of object | required | a [`Scale`](#type-scale), followed by a [`Translation`](#type-translation) only where the format's convention gives one |

<a id="type-scale"></a>**`Scale`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"scale"` |
| `scale` | array of number | required | one number per axis |

<a id="type-translation"></a>**`Translation`**:

| member | type | presence | value |
|---|---|---|---|
| `type` | string | required | `"translation"` |
| `translation` | array of number | required | one number per axis ([§5](#5-units), **Translations**) |

<a id="type-omero"></a>**`Omero`**:

| member | type | presence | value |
|---|---|---|---|
| `channels` | array of [`OmeroChannel`](#type-omerochannel) | required | one per channel, as the format's convention gives them |

<a id="type-omerochannel"></a>**`OmeroChannel`**:

| member | type | presence | value |
|---|---|---|---|
| `label` | string | required | the channel's name |
| `color` | string | required | its color, six hexadecimal digits `RRGGBB` |
| `active` | boolean | required | `true` |
| `window` | [`Window`](#type-window) | optional | present when the format's convention gives the channel a window |

A format's convention may give a channel members of its own after these (DICOM's
`inverted`); OME-Zarr's copies a store's own `omero`. The store conventions' images (N5's
multiscales, OME-Zarr's migrated groups) carry the store's own axes and level paths, so their
documents define their OME metadata themselves.

<a id="type-window"></a>**`Window`**:

| member | type | presence | value |
|---|---|---|---|
| `min` | number | required | the least value of the data's range |
| `max` | number | required | the greatest value of the data's range |
| `start` | number | required | the value shown as black |
| `end` | number | required | the value shown at full intensity |

**A collection.** A convention whose source holds several images may lay them out as a
**bioformats2raw collection** (the OME-NGFF 0.5 `bioformats2raw.layout`), whose
<a id="table-collection"></a>entries are:

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`CollectionRoot`](#type-collectionroot) | the root, which declares the convention ([§2](#2-attributes)) |
| `OME/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`SeriesGroup`](#type-seriesgroup) | the list of the images |
| `<k>/zarr.json` | group | [`ImageGroup`](#type-imagegroup) | image `k`, numbered from 0 |

`<k>` is an image's index in decimal. Where the format's convention lays out no image (a
source that has none), the root has no `ome` member and there is no `OME` group; the
convention says when.

<a id="type-collectionroot"></a>**`CollectionRoot`**, the root's attributes:

| member | type | presence | value |
|---|---|---|---|
| `ome` | object | optional | `{"version": "0.5", "bioformats2raw.layout": 3}`, present when the collection has an image |
| `zarr_conventions`, `refkv_zarrified` | | required | a [`Declaration`](#type-declaration) |

<a id="type-seriesgroup"></a>**`SeriesGroup`**, `OME/zarr.json`'s attributes; it declares no convention:

| member | type | presence | value |
|---|---|---|---|
| `ome` | object | required | `{"version": "0.5", "series": [...]}`, `series` the images' paths, `"0"`, `"1"`, ..., in order |

## 5. Units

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

A **length** in one of these units converts to another by the units'
sizes in metres: micrometer 1e-6, nanometer 1e-9, millimeter 1e-3,
centimeter 1e-2, meter 1, angstrom 1e-10, picometer 1e-12, inch 0.0254,
foot 0.3048. A value `v` in unit `a` is `v × (size(a) / size(b))` in unit
`b` (the division first).

**Translations.** Where a convention places an image in space ([§4](#4-images)), the
translation applies to every level, and is 0 for every axis it does not
name. A position given for the centre of an image of level-0 size
`W0 × H0` with x and y scales `sx`, `sy` becomes the translation
`x = cx − W0 × sx / 2`, `y = cy − H0 × sy / 2` (products first).

## 6. Source metadata as JSON

A convention's "Source metadata" section lists, for each node, the source's
fields and how each becomes a member of `S`. Unless it says otherwise:

- **Names.** A field's member is named as the format's own specification
  names the field, and members appear in the order the section lists them.
  A field the source does not have is absent (not `null`). The order of an
  object's members is not significant: producers compare JSON values
  ([spec/zarrify.md §1.1](zarrify.md#11-output-and-equivalence)), and a
  JavaScript producer cannot keep integer-like names in place.
- **Values** become JSON by their kind, as the table says; a format's document names these
  types in its own tables:

  | kind of value | type | JSON |
  |---|---|---|
  | an integer | <a id="type-integer"></a>`Integer` | a JSON integer (an optional `-` and decimal digits, without a fraction or an exponent) of its exact value, whatever its magnitude |
  | a floating-point number | <a id="type-float"></a>`Float` | a number, the source's value converted to binary64 exactly (a binary32 value included); NaN, +∞ and −∞ are the strings `"NaN"`, `"Infinity"` and `"-Infinity"`, as Zarr fill values are. −0 may be written as `0` or `-0.0`; the two are equal |
  | a text field | <a id="type-text"></a>`Text` | a **text value**: a string, or the object `{"latin1": T}` (below) |
  | a name taken from the source (an attribute's or a chunk's name) | <a id="type-name"></a>`Name` | a string, read as a text value is but without the tag: UTF-8 if valid, else ISO 8859-1 |
  | an array of values | `array of T` | an array, in order |
  | opaque bytes (binary fields and payloads a convention does not decode) | <a id="type-base64"></a>`Base64` | the string of their base64 encoding (RFC 4648 §4, with padding) |

- **Text values.** A fixed-size character field's text is its bytes up to the first NUL (all
  of them if there is none). If the bytes are valid UTF-8, the text value is the JSON string
  they encode. Otherwise it is the object `{"latin1": T}`, where `T` is the string in which
  each byte `b` is the code point U+00`bb` (ISO 8859-1, not windows-1252, which some decoders
  give for that label). The tag keeps two byte strings that would read alike apart (`C3 A9`
  is `"é"`, `E9` is `{"latin1": "é"}`), so the bytes can always be recovered.
- **Names from the source.** When two names of one object read alike, the first, in the order the convention
  gives, is kept and the others are left out (their values are not read).

Producers compare these as JSON values: numbers by their values (an integer
exactly, every digit), strings by their characters
([spec/zarrify.md §1.1](zarrify.md#11-output-and-equivalence)).

An `Integer` past 2^53 − 1 in magnitude has more digits than a binary64
value holds, so a consumer that needs its exact value parses integers as
big integers. In JavaScript, `JSON.parse` with a reviver that turns into a
`BigInt` only a number whose source text (`context.source`) matches
`^-?(0|[1-9][0-9]*)$` and that lies outside −(2^53 − 1) to 2^53 − 1 (any
other number, one with a fraction or an exponent among them, stays a
binary64); an engine whose `JSON.parse` gives a reviver no source text needs
a lossless JSON parser instead. Python's `json` module reads every integer
exactly. A convention that reads an integer from decimal text reads it within
the range its format declares for the value (as DICOM declares an `IS`
value's, and ND2 an XML variant's by its runtype), or, where the format
declares none, within a range the convention sets and says: an integer
outside that range is no value of the format, and the convention reads it as
it reads text that is not a number. An integer of the source's binary fields
is within its field's width.

These rules apply to values the convention translates from the source's
bytes. Members copied from a JSON document of the source (a store's
attributes) are copied as JSON values, not translated: their numbers are
read as [spec/zarrify.md §1.6](zarrify.md#16-json-documents) says. A
number written as an integer (no fraction or exponent) is copied exactly,
every digit, even beyond 2^53 − 1, and written back so; any other number is
its binary64 value. Where a convention uses a number in the layout, it uses
the binary64 value.

## 7. Source values as arrays

A value that is too large for JSON, that is a column of numbers, or that is
opaque is an array of the source metadata node (but for FLAC's pictures, [§2](#2-attributes)). Each such array's
`zarr.json` is as in [§3](#3-arrays), with `fill_value` 0 unless the convention says
otherwise, `codecs` `[{"name": "bytes", "configuration": {"endian": E}}]`
(`[{"name": "bytes"}]` for one-byte data types), where `E` is `"little"`
unless the convention gives the source's byte order, followed by `numcodecs.zlib`
(`{"name": "numcodecs.zlib", "configuration": {"level": 1}}`) when the convention
keeps the source's deflate-compressed chunks, and the `dimension_names` the
convention gives (none when it gives none). Its attributes are empty, or the
declaration of the convention with the array's own source metadata.

<a id="type-sourcearray"></a>**`SourceArray`**, such an array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) but for these members:

| member | type | presence | value |
|---|---|---|---|
| `fill_value` | number | required | `0`, unless the convention says otherwise |
| `codecs` | array of object | required | `[{"name": "bytes", "configuration": {"endian": E}}]`, or `[{"name": "bytes"}]` for a one-byte data type, followed by `{"name": "numcodecs.zlib", "configuration": {"level": 1}}` when the convention keeps the source's deflate-compressed chunks |
| `dimension_names` | array of string | optional | the names the convention gives; absent when it gives none |
| `attributes` | object | required | `{}`, or a [`Declaration`](#type-declaration) with the array's own source metadata |

Its forms, each detailed below:

| form | node | data type | shape | dimension names | chunk shape |
|---|---|---|---|---|---|
| <a id="type-stream"></a>a stream | array | its values' | the image's frame grid | the convention's | the convention's |
| <a id="type-bytes"></a>bytes | array | `uint8` | `[n]`, `n ≥ 1` | `["byte"]` | `[ceil(n / k)]`, `k = ceil(n / 2^24)` |
| <a id="type-contiguous"></a>contiguous values | array | its values' | `S` | the convention's | cut as below |
| <a id="type-family"></a>a family of byte values of one length `L` | array | `uint8` | `[count, L]` | `["index", "byte"]` | as contiguous values, or `[1, L]` |
| a family of byte values, otherwise | group of the arrays `offsets` and `data` | `int64` and `uint8` | `[count + 1]` and `[total]` | the convention's | as contiguous values, and `[ceil(total / k)]`, `k = ceil(total / 2^20)` |

- **A stream** (one typed value per frame, or per plane) has the data type
  of its values. It is shaped to the image's frame grid, as the convention
  defines it, so that its index along each axis is the image's.
- **Bytes** (a value the convention does not decode) are a 1-D `uint8`
  array, dimension `byte`, of the value's length `n` (at least 1). With
  `k = ceil(n / 2^24)` chunks of `ceil(n / k)` bytes each, the last chunk
  is padded with zero bytes: Zarr stores edge chunks whole.
- **Contiguous values** (an array of shape `S`, of rank `r`, whose elements
  of `e` bytes the source holds contiguously in row-major order, as rows of
  numbers or of fixed-size records) are cut so that no chunk holds more than
  2^24 bytes and none lies outside the array. With `s_j = e × S[j+1] × … ×
  S[r−1]`, the bytes of one index along axis `j`, and `L` the chunk limit
  (2^24 bytes unless the convention gives another), an axis `j` with
  `s_j ≤ L` and `n = S[j]` is cut into `k = ceil(n / floor(L / s_j))`
  chunks, or rather, among the counts `q = k`, …, `min(2k, n)` (each with
  chunks of `c = ceil(n / q)` indices and the edge padding
  `(ceil(n / c) × c − n) × s_j` bytes), the first whose padding is at most
  1024 bytes, or, if none is, the one with the least padding (the first of
  equals), when that padding is at most 64512 bytes (2^16 − 2^10) and,
  times the number of edge chunks (`S[0] × … × S[j−1]`), at most 2^20
  bytes or 1/64 of the array's bytes (`floor(e × S[0] × … × S[r−1] / 64)`),
  whichever is larger. The cut axis `a` is the first `j` with
  `s_j ≤ L` (`e` is at most `L`) that some such count fits, or the last axis,
  with `k` chunks, if none does. The chunk shape is
  1 along the axes before `a`, `c` along `a` and `S[j]` along those after,
  and the grid has `ceil(n / c)` chunks along `a`. The chunk at
  `(i_0, …, i_{a−1}, q, 0, …, 0)` is the `m × s_a` bytes, `m = min(c, n −
  q × c)`, that start `((… (i_0 × S[1] + i_1) × … ) × S[a−1] + i_{a−1}) × n
  × s_a + q × c × s_a` bytes into the values; when `m < c` it is padded with
  `(c − m) × s_a` zero bytes, a literal of the reference when the reference
  fits in a payload ([spec/zarrify.md §1.2](zarrify.md#12-input)), and otherwise the chunk is copied with
  its padding. (A profile may name that literal's bytes as a range of its zero
  data source instead, as [spec/zarrify.md §1.2](zarrify.md#12-input) allows: the
  chunk is copied all the same when the reference, with the literal, would not
  fit.) An array of rank 0 is one chunk; an array with a size of 0 has no
  chunks, and the chunk shape `max(1, S[j])`.
- **A family of byte values** (one value per index `i`, such as a per-frame
  blob) is:
  - when every member has the same length `L`, a 2-D `uint8` array of shape
    `[count, L]`, dimensions `index` and `byte`, where `count` is the largest
    index plus 1. When every index has a member and each member starts where
    the one before it ends in the source, the array is contiguous values
    (below), cut as they are. Otherwise, when `L` is at most 2^24, its chunks
    are `[1, L]`, one per member, and an index without a member has no
    chunk; and when `L` is over 2^24, the family takes the next form.
  - otherwise, a group with two arrays:
    - `offsets`: `int64`, of shape `[count + 1]`, cut as contiguous values
      (below). `offsets[i]`
      is where member `i` starts in `data`, and `offsets[count]` is the total
      length (an absent member is empty).
    - `data`: `uint8`, of that total length, holding the members in index
      order, in `k = ceil(total / 2^20)` chunks of `ceil(total / k)` bytes
      (the last padded with zero bytes). It is present only when
      the total is at least 1.

What each chunk holds is these bytes. A producer references them in the
source where it can, and copies them where it must: when the values are
scattered, or when the convention reorders them. Within a chunk of a
family's `data`, the pieces of members that are adjacent in the source (one
ends where the next starts) are one range, so members stored one after
another, such as a TIFF's contiguous strips, are referenced, not copied.

## 8. The source's bytes

Every convention's hierarchy references the bytes it was made from, under `refkv_source`, and
records nothing of how a producer read them: no structure of the source beyond what the
convention presents. A reader that wants a value the hierarchy does not present reads it from
those bytes, by the format's own specification. Which entries hold them depends on the input
([spec/zarrify.md §1.2](zarrify.md#12-input), [§1.4](zarrify.md#14-store-inputs)):

- **A file.** The entry `refkv_source/file` is a reference whose single range is `(0, 0, Z)`,
  the whole file, `Z` its size, and the root's [`Source`](#type-source) has the member `size`,
  `Z`. There is no such entry when `Z` is 0.
- **A store**, or a file its profile reads as a store
  ([spec/zarrify.md §1.8](zarrify.md#18-files-read-as-stores)), whose objects are then the files
  it found, the named one and those its profile probed for, read or not. Every object whose size `s` is not 0, and that no other entry of the hierarchy
  references whole (by a range of that object from 0, of `s` bytes, as a chunk object's entry
  does), is the entry `refkv_source/objects/<k>`, `k` its key escaped (below), a reference
  whose single range is the whole object. The keys of the objects of size 0 are the member `empty`
  of `refkv_source`'s source metadata ([§2](#2-attributes)), and the keys the listing ignores
  and records ([spec/zarrify.md §1.4](zarrify.md#14-store-inputs)) its member `ignored`, each in
  ascending order of their UTF-8 bytes, and each present only when it is not empty. So every
  object of the store is referenced whole, in one range, by an entry, or named in `empty`, and the
  listing is recovered from the hierarchy.

A file that is an archive of entries (a Zarr v3 zip, a `.SAFE.zip`) is a file: its bytes are
`refkv_source/file`, and the names its listing ignores and records are `refkv_source`'s `ignored`,
as a store's are. A format's convention may record more of its listing beside them (a SAFE
product's empty directories, `empty_dirs`), and says so.

<a id="table-source"></a>**The source's entries**, under `refkv_source` ([§11.5](#115-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node ([§2](#2-attributes)), present when it has source metadata or arrays: at least its `empty` or `ignored` member when either is present |
| `refkv_source/file` | object | the reference `(0, 0, Z)` | a file's bytes, whole; present when `Z` is not 0 |
| `refkv_source/objects/<k>` | object | the reference `(i, 0, s)`, `i` the object's source | an object of a store (or of a file read as one) that no other entry references whole, and whose size `s` is not 0 |

**Escaping.** A last segment that a Zarr reader would take for a node's document does not end a
key under `refkv_source/objects/`: when the last segment of `k` is `zarr.json`, `.zarray` or
`.zgroup` followed by any number (zero included) of `~`, one `~` is appended to it. So
`zarr.json` is kept at `refkv_source/objects/zarr.json~`, `a/.zgroup` at
`refkv_source/objects/a/.zgroup~`, and `zarr.json~` at `refkv_source/objects/zarr.json~~`. The
escape is one to one: a key whose last segment is one of these names followed by at least one
`~` is the object's key with one `~` removed, and every other key is the object's. No Zarr v3 or
Zarr v2 reader then opens a node under `refkv_source/objects/`, and none opens one at
`refkv_source/file`.

**Checking the source** (informative). The source an archive references may change after it is
made: a file re-published under one name, an object of a store replaced. The source table pins
each of these references' sources ([spec/refkv.md §5.1](refkv.md#51-pins)): a file input's with its
size, and its strong ETag when every response gave the same one ([spec/zarrify.md §1.2](zarrify.md#12-input));
a store's objects, and a file read as a store's, with their sizes alone
([spec/zarrify.md §1.4](zarrify.md#14-store-inputs), [§1.8](zarrify.md#18-files-read-as-stores)). A
reader that reads any range of a pinned source, a chunk's or this entry's, fails rather than return
the bytes of a source whose pin no longer holds; but a size pin does not tell apart two objects of
one size. **An object of a store replaced by another of the same size is detected only in an
archive made with checksums** ([spec/zarrify.md §1.2](zarrify.md#12-input), **Checksums**): such an
archive carries the CRC-32C of each referenced range, `refkv_source/file`'s and each
`refkv_source/objects/<k>`'s among them, and reading that entry whole checks the whole file, or
object, against the bytes the archive was made from, which a size pin does not, and which no ETag
gives for a local file or for a server that sends none. To detect such a replacement, make a store's
archive with checksums. refkv's `refkv.build.read_source`, which re-parses a
file input for what the convention does not present, compares the file's size with the one the
root records.

These entries are references, not nodes. A hierarchy whose root is an array has them, and
`refkv_source/zarr.json`, as plain keys of the archive. A node of the presented hierarchy at
`refkv_source` or below it rejects the input, as each convention says where its source can name
such a node.

## 9. Dataset layouts

A source whose image layout ([§4](#4-images)) serves viewers can also be
presented, in the same hierarchy, as a **dataset**: a group that xarray and
other labeled-array readers open as a dataset, whose arrays are its data
variables and coordinate variables, with dimensions named by
`dimension_names` and coordinates that give each index a position. The two
layouts reference the same bytes of the source; neither copies the other's
chunks. A format has a dataset layout when its dataset convention exists:
a convention of its own, named `<p>-dataset` for the format `p`, with its
own UUID, schema and document (`zarrify/<p>-dataset.md`), which
specifies the layout's variables and where each comes from. This section
holds what every dataset layout shares.

**The node.** The dataset is a child group of the root, at the path the
dataset convention gives (`dataset` unless it says otherwise). The root
names it in `layouts` ([§2](#2-attributes)). The group declares the dataset
convention as a root declares its format's ([§2](#2-attributes)): its
`refkv_zarrified` has `profile` (`<p>-dataset`), `version`,
`source` and the source metadata member `"<p>-dataset"`, so that the group
describes itself when it is copied out of the hierarchy. OME-NGFF readers
ignore it, as they do `refkv_source`. The group has no source metadata
node of its own: the references to the source's bytes ([§8](#8-the-sources-bytes)) are the
root's `refkv_source`, which a copied-out group no longer has.

**Variables.** Every array of the group is as in [§3](#3-arrays), with
`dimension_names`, and is a data variable or a coordinate variable:

- A **data variable** holds the source's values. Its shape, data type,
  chunk grid and codecs are those of the image layout's array for the same
  values, its dimensions are named as the dataset convention says (a
  stack's index dimension by what it indexes, `section` or `volume`, not
  by an image axis type), and its chunks are the same references as that
  array's chunks, range for range (an edge chunk's copy is copied again).
  A data variable's attributes hold, when the convention gives them, the
  CF attributes `long_name` and `actual_range` (`[min, max]`, two numbers).
- A **coordinate variable** gives the positions along one dimension: a
  1-D array named as the dimension, of that dimension's length `n`, with
  the attribute `units`, a UDUNITS symbol or name (`angstrom`,
  `micrometer`, `second`), and the chunk shape `[min(n, 2^17)]`. Its
  values are derived from the source's header (the source holds no such
  bytes), so its chunks are bytes entries, in one of two forms:
  - **regular steps** `o + i × s`, the common case, are stored as the
    **index**: a `uint32` array of the values `0 … n − 1` with the CF
    attributes `scale_factor` (`s`) and `add_offset` (`o`), both binary64,
    which a CF-decoding reader (xarray) turns into `i × s + o` in binary64
    (the product first), and the codecs `[{"name": "numcodecs.delta",
    "configuration": {"dtype": "<u4"}}, {"name": "bytes", "configuration":
    {"endian": "little"}}, {"name": "gzip", "configuration": {"level": 6}}]`.
    A chunk's bytes are its indexes delta-coded (the first as it is, each
    other less the one before: `q × c, 1, 1, …`, the ramp going on past
    `n` into the last chunk's padding), as little-endian `uint32`, then one
    gzip member (RFC 1952, no name, time or extra field) of a deflate stream
    at level 6. A ramp of a million positions is then a few kilobytes.
  - **irregular positions** are stored as they are: `float64` values in
    little-endian byte order (`[{"name": "bytes", "configuration":
    {"endian": "little"}}]`), the last chunk padded with zero bytes.

  A dimension without a coordinate variable is allowed, and is how a
  dataset convention leaves out a position it cannot give (an axis with no
  valid voxel size, a stack's index).

Variables have no other attributes, and the group's attributes are
`zarr_conventions` and `refkv_zarrified` alone.

<a id="type-datasetgroup"></a>**`DatasetGroup`**, the dataset's attributes: a
[`Declaration`](#type-declaration) whose `refkv_zarrified` is a
[`RootProperty`](#type-rootproperty) of the profile `<p>-dataset`, with no `layouts`, and the
source metadata member `"<p>-dataset"` the dataset convention gives.

<a id="type-datavariable"></a>**`DataVariable`**: the [`ArrayDocument`](#type-arraydocument)
of the image layout's array for the same values, but for:

| member | type | presence | value |
|---|---|---|---|
| `dimension_names` | array of string | required | as the dataset convention names them |
| `attributes` | object | required | the CF attributes the convention gives: `long_name` (string) and `actual_range` (`[min, max]`, two numbers), each optional; else `{}` |

<a id="type-coordinatevariable"></a>**`CoordinateVariable`**, named as its dimension `d`: an
[`ArrayDocument`](#type-arraydocument) of one dimension, of its length `n`, with the chunk
shape `[min(n, 2^17)]` and the `dimension_names` `[d]`, and, by its form:

| member | regular steps (the index) | irregular positions |
|---|---|---|
| `data_type` | `"uint32"` | `"float64"` |
| `codecs` | `[{"name": "numcodecs.delta", "configuration": {"dtype": "<u4"}}, {"name": "bytes", "configuration": {"endian": "little"}}, {"name": "gzip", "configuration": {"level": 6}}]` | `[{"name": "bytes", "configuration": {"endian": "little"}}]` |
| `attributes` | `units` (string), `scale_factor` (`s`, number), `add_offset` (`o`, number) | `units` (string) |
| a chunk's bytes | its indexes, delta-coded, as little-endian `uint32`, in one gzip member | its positions, little-endian `float64`, the last chunk padded with zero bytes |

**Equivalence.** A dataset layout is compared entry for entry with the rest
of the hierarchy ([spec/zarrify.md §1.1](zarrify.md#11-output-and-equivalence)):
its coordinate values are the numbers its convention computes, in binary64,
from the header's values, with the operations it gives in their order, so
that every producer writes the same values. A deflated coordinate chunk is
the one place a producer compresses bytes it computed, and deflate streams
differ between encoders, so such chunks are compared by the indexes they
decode to, not byte for byte.

## 10. Coded streams

Audio and video formats code each frame (an MP3 or AAC frame, an H.264 or
HEVC picture) into a run of bytes that a decoder can only decode after the
frames it depends on: an MP3 frame's bit reservoir reaches into the frames
before it, an AAC frame overlaps the one before it, and an H.264 or HEVC
picture is predicted from other pictures, back to the last keyframe. A chunk of
such a stream's samples therefore holds the frames it decodes to and the
frames before them that a decoder must decode first, its **lead-in**. The
array-to-bytes codec `refkv.stream` decodes such a chunk.

**The codec.** `{"name": "refkv.stream", "configuration": C}`, where `C` is a
<a id="type-streamconfiguration"></a>**`StreamConfiguration`**:

| member | type | presence | value |
|---|---|---|---|
| `format` | string | required | the coding of the frames: `"mp3"` (MPEG-1, 2 or 2.5 Layer III frames), `"aac"` (raw AAC frames, without ADTS headers), `"flac"` (FLAC frames, [RFC 9639 §9](https://www.rfc-editor.org/rfc/rfc9639#section-9)), `"h264"` (H.264 access units as an MP4 file holds them: each NAL unit preceded by its length, in the length's size the setup gives), `"hevc"` (HEVC access units, the same way), `"av1"` (AV1 temporal units as an MP4 file holds them: OBUs with their sizes) or `"vp9"` (VP9 frames or superframes) |
| `setup` | string | optional | when the format has one: the decoder's configuration, base64 ([RFC 4648 §4](https://www.rfc-editor.org/rfc/rfc4648#section-4)): for `"aac"` the AudioSpecificConfig (ISO/IEC 14496-3 §1.6.2.1), HE-AAC's and HE-AAC v2's with it, for `"flac"` `fLaC` and the stream's STREAMINFO block, header included (42 bytes: the form ffmpeg's decoder and WebCodecs' `description` take), for `"h264"` the AVCDecoderConfigurationRecord (an MP4 file's avcC box, ISO/IEC 14496-15 §5.3.3.1), which holds the parameter sets, for `"hevc"` the HEVCDecoderConfigurationRecord (an MP4 file's hvcC box, ISO/IEC 14496-15 §8.3.3.1), which holds the VPS, SPS and PPS and the NAL unit lengths' size (the form WebCodecs' `description` takes for both) |
| `plane` | string | optional | for `"h264"`, `"hevc"`, `"av1"` and `"vp9"` only: the plane of a decoded picture the array holds, `"y"`, `"u"` or `"v"` (`"y"` of a 4:0:0 picture, which has no other) |

There are no other members.

<a id="type-streamchunk"></a>**A chunk's bytes** (a **`StreamChunk`**) are a header, then the
frames, in this order:

| part | encoding | value |
|---|---|---|
| count | varint | `n`, the frames' count |
| for each frame, in the order of the frames | varint, then zigzag varint | its `size`, then its `position` less the previous frame's (the first frame's less −1) |
| the frames | bytes | the `n` frames, each `size` bytes, one after the other, in decode order |

A **varint** is an unsigned integer as protobuf encodes it, 7 bits a byte,
the least significant first, the high bit set on every byte but the last;
a **zigzag varint** is the varint of `2d` for `d ≥ 0` and of `−2d − 1` for
`d < 0`. So a lead-in frame (−1 after −1) costs one byte for its position,
and a frame whose output follows the one before it (`s` samples on, or one
picture on) one or two. A header that ends inside a varint, or whose sizes
do not add up to the bytes after it, is an error.

**Decoding a chunk.** A decoder of the format, set up with `setup` and in
its initial state, is given the frames in order, one frame each time. Each
frame decodes to some outputs: for audio, `s` samples of each channel; for
video, one picture. The output of frame `k` goes to the chunk's row
`position[k]` on, along the array's first axis: for audio, the `s` rows
from `position[k]`, `[s, channels]`; for video, the one row `position[k]`,
`[1, height, width]` of the plane. A frame of position −1 is decoded and
its output dropped: it is the chunk's lead-in. Every row no frame fills is
the fill value: the rows past the array's end in its last chunk, and the
rows of a frame the decoder gives no output for. An output that does not
fit its rows, or whose shape is not the array's, is an error, and so is a `plane` of `"u"` or `"v"`
of a stream whose pictures are 4:0:0, which have no such plane. The outputs
are the decoder's own samples, with no conversion: `float32` for MP3 and
AAC, the stream's integer samples for FLAC (of the bits per sample the
setup gives, in the array's signed integer type: a decoder that gives them
in the high bits of a wider integer is shifted back), and the planes of a
4:2:0 or 4:2:2 picture for H.264, HEVC, AV1 and VP9 (`u` and `v` half the size of `y` along each
axis, or along `x` alone for 4:2:2, rounded up), or the `y` plane alone of a 4:0:0 HEVC picture, `uint8` for 8 bits a sample and `uint16` for 10 or
12, the sample's value (from 0 to 2^bits − 1, not scaled to the type's range).

The outputs are placed by the frame each comes from, whatever order the
decoder gives them in: an H.264 or HEVC decoder outputs pictures in
presentation order, after a delay, and may emit nothing for a frame it
cannot decode (an HEVC decoder skips the RASL pictures of the CRA picture it
starts from, and those of a BLA picture).
A decoder that cannot say which frame an output comes from does not decode
this codec. Nor does one whose output for a frame depends on more than a
bounded run of the frames before it, such as ffmpeg's fixed-point MP3
decoder, which carries its rounding error from frame to frame, so a chunk
it decodes from the lead-in differs from the stream by a unit here and
there. ffmpeg's float MP3 decoder, its AAC decoder, its FLAC decoder, its
H.264, HEVC and VP9 decoders and libdav1d for AV1 (the implementations' decoders, through
PyAV) decode it.

**Determinism.** A chunk decodes to the same values every time, and, for
MP3, FLAC, H.264, HEVC, AV1 and VP9, to the values a decoder of the whole stream gives
(FLAC, H.264, HEVC, AV1 and VP9 decoding is exact by their standards; a FLAC frame depends
on no other, so it needs no lead-in). AAC's perceptual noise substitution
fills a band with noise from a pseudo-random generator whose state runs on
from frame to frame, so a chunk's noise bands differ from those of a
decoder of the whole stream; every other value is the same. So does HE-AAC's SBR, whose added noise
and tones run on likewise, in every band it fills: the top half of the spectrum. A chunk's values
are its own there, of the stream's level, and the low band's are the stream's less the error the
SBR's filter banks leave (about 70 dB below a tone, measured with ffmpeg's decoder, a lead-in of
at least 32 frames reaching HE-AAC v2's parametric stereo headers).

**Producing a chunk.** A convention says which frames are a chunk's own,
where each one's output goes, and which frames before them are its
lead-in ([zarrify/mp3.md §8.2](zarrify/mp3.md#82-chunks),
[zarrify/mp4.md §8.3](zarrify/mp4.md#83-chunks),
[zarrify/flac.md §8.2](zarrify/flac.md#82-shards)). A zarrifier
writes the header as a literal range, then the frames as ranges of the
source, a frame that starts where the one before it ends extending that
one's range. The bytes between two frames of the source are in no range,
so a decoder never sees them: one that looked for a run of frames to lock
onto would drop the frames before them, and one that reset its state would
decode the frame after them from nothing. The header holds the frames'
sizes and positions, which are the source's structure, not its samples
([spec/zarrify.md §1.2](zarrify.md#12-input)).

## 11. Format documents

What every format's document, `zarrify/<p>.md`, would otherwise say in
the same words is stated here once, and each document cites it.

### 11.1 Parts

A format's document has two parts. Part 1 is the format's convention: the Zarr layout, which Part 2 cites as "the convention §n".
Part 2 is the format's profile ([spec/zarrify.md, Profiles](zarrify.md#profiles)):
how refkv reads the source, which inputs it rejects, and how each chunk
references the source. The document is numbered on its own, Part 2 after
Part 1, and other documents cite it by name. A dataset layout's document
([§9](#9-dataset-layouts)) is a convention alone.

### 11.2 Declaration

A format's convention starts with its declaration ([§2](#2-attributes)), its
section 1, which shows its CMO ([§1](#1-conventions)) at the version its
header states. Unless the declaration says otherwise:

- the root declares the convention with `"profile": "<p>"`, the convention's
  version as `version`, and the input's URL as `source.url` (a file's URL,
  or a store's, ending in `/`), with a file's size as `source.size`
  ([§8](#8-the-sources-bytes));
- `refkv_source` declares it too when it has source metadata ([§2](#2-attributes),
  [§8](#8-the-sources-bytes)).

The declaration names what is the format's own: the root's source metadata,
the member `"<p>"`, when the root has any, the other nodes that declare the
convention, and the other arrays that have no attributes. A dataset layout's
declaration is [§9](#9-dataset-layouts)'s.

### 11.3 The source's bytes

Every format's hierarchy references the source's bytes as [§8](#8-the-sources-bytes) says, and
its entries table has the rows of [the source's entries](#table-source) it can have: a file
format's, `refkv_source/file`; a store's, or a file read as a store's, `refkv_source/objects/<k>`.
A format's convention says nothing else of how its parser reads the source: refkv's IR, and each
format's model of the source in it, are internal ([design/IR.md](../design/IR.md)). Part 2 may
still describe the parser's **description** of the source, which its projection, and a layout
plugin through `refkv.build` ([spec/layout.md](layout.md)), read, in terms of that model, linking
the format's source model in `design/source-models/`: the convention's output is what Part 1
states, however the description gives it, and the description changes with the parser, under no
version.

### 11.4 Equivalence

Hierarchies of one source are compared entry for entry, `refkv_source` included
([spec/zarrify.md §1.1](zarrify.md#11-output-and-equivalence)).

### 11.5 Layout tables

A format's document describes the hierarchy its convention specifies in tables, so that a
reader can model every node and attribute the convention writes as a record type from the
tables alone. The prose stays the definition of what a table cannot hold: an algorithm, a
rationale, an example.

**The entries table.** Part 1 has, before its section 1 (after any paragraphs that introduce
it), the section **Layout**, unnumbered, whose anchor is `#layout` and whose table has one row per entry, or family of entries,
of the hierarchy, root first, with these columns:

| column | holds |
|---|---|
| prefix | the entry's key below the hierarchy's root. `<name>` is a placeholder, defined in a table of placeholders after the entries table, for one key segment unless its definition says it stands for several; `*` is any one segment and `**` any number of segments. An attribute's prefix is its document's key followed by `#` and the JSON Pointer (RFC 6901) of the member in the document, `zarr.json#/attributes/ome` |
| type | `group` or `array` (a node's `zarr.json`), `attribute` (a member of a node's attributes, or a member of one), `chunk` (a chunk's key, or a shard's), `object` (an entry that references a file or a store's object whole: `refkv_source/file`, under `refkv_source/objects/`, or at a key the format's convention gives) or `subtree` (a family of entries another table lists) |
| structure | a link to what defines the entry: for a node, its document's type; for an attribute, the member's type; for a chunk, its bytes' composition; for a subtree, its table. A constant is written as it is |
| description | what the entry is, when it is present, and the section of the prose that defines it |

Every entry the format writes matches exactly one row of type `group`, `array`, `chunk`,
`object` or `subtree`. The references to the source's bytes are the rows of
[the source's entries](#table-source) ([§8](#8-the-sources-bytes)) the format can have; a
collection's entries are [§4](#4-images)'s [table](#table-collection).

**Type tables.** A structured value (a node's document, an attribute, an object of the
source metadata) is defined once, by a **type table**: a line naming the type in bold,
`**`Name`**`, preceded by the anchor `<a id="type-<name>"></a>` (`<name>` the name in lower
case), then a table of its members:

| column | holds |
|---|---|
| member | the member's name; `"<p>"` and other placeholders for a name the value column gives; a description in words for a family of members (one per field of the header) |
| type | a JSON type (`string`, `integer`, `number`, `boolean`, `null`, `object`, `array of T`, `object of T` for an object whose members are all `T`), a type of [§6](#6-source-metadata-as-json) (`Integer`, `Float`, `Text`, `Name`, `Base64`), or a link to another type table; `A or B` for either |
| presence | `required` or `optional`: an optional member's condition is in its value |
| value | the member's meaning and constraints: a constant, the values it may take, its order |

The members are in the order the producer writes them, which the reader need not keep
([§6](#6-source-metadata-as-json)). A format's types are named with its own prefix
(`Nifti…`); the types of this document and of [spec/zarrify.md](zarrify.md) are shared, and
each format's document links them rather than repeating them. A type that is a shared one
but for some members (an array's [`ArrayDocument`](#type-arraydocument)) lists those
members only, and says so. A type table stands where the prose defines the type, in place of
a list of its members.

**Chunk tables.** A chunk is a reference to the source's bytes, or bytes that the archive
holds ([spec/zarrify.md §1.1](zarrify.md#11-output-and-equivalence)). A chunk type lists the
ranges of the reference, in order, with these columns:

| column | holds |
|---|---|
| part | what the range holds |
| range | a source range `(i, offset, length)` of source `i` as [spec/zarrify.md](zarrify.md)'s [`Range`](zarrify.md#type-range) numbers it, a literal range, a range of a data source, or `bytes`, when the chunk is a bytes entry |
| presence | `required` or `optional`: an optional range's condition is in its value |
| value | its offset and length, or its bytes, and their constraints |

A shard's composition is [spec/zarrify.md §2.1](zarrify.md#21-virtual-shards)'s
[`Shard`](zarrify.md#type-shard), of the inner chunks a format's chunk type gives.

**Unions and tuples.** A type that is one of several forms is a table with the columns
`form` and `when`, one row per form. A JSON array whose elements differ by position is a table
with the columns `element`, `type` and `value`, one row per position.

**Binary layouts.** Bytes whose structure a type gives (a chunk's header, a record of the
source) are a table with the columns `part`, `encoding` and `value`, its rows in the order of
the bytes, as [§10](#10-coded-streams)'s [`StreamChunk`](#type-streamchunk).

**Placeholders and other lists.** A table of placeholders has the columns `placeholder` and
`value`. A list whose items share the same parts (a code's meanings, the members of an
object) is a table, one row per item and one column per part.

## 12. GRIB messages

The codec `refkv.grib`, which decodes a field of a GRIB edition 2 message, is GRIB's own and is
specified with its convention, in [grib §3.4](zarrify/grib.md#34-the-codec-refkvgrib).
