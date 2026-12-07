# HDF5

The Zarr layout of an HDF5 file, NWB files (Neurodata Without Borders 2.x) first among them:
a group per HDF5 group and an array per dataset, at their paths, with the file's attributes,
links and object references in the members of hdmf-zarr's Zarr v3 convention, so that pynwb's
`NWBZarrIO` opens a zarrified NWB file. The rules it shares with refkv's other conventions are
stated for it in [Part 3](#part-3-the-conventions-general-rules). How refkv produces
this layout as a reference store, and the subset of HDF5 that it reads, is the HDF5 profile,
[Part 2](#part-2-the-profile) below. The design note is
[design/plans/nwb.md](../../design/plans/nwb.md).

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `6c006834-424b-451b-b786-f8c502ec32af` ·
Schema: [schema.json](schema.json)

Changes: [changes/hdf5/](changes/), one file per change.

Added 2026-10-29.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§13](#13-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is on the source metadata node ([§9](#9-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

This convention gives a layout to every HDF5 file whose structure the profile reads
([§8.3](#83-checks)). An object or attribute it cannot present is left out of the hierarchy and
recorded ([§7.4](#74-what-is-not-presented)); its bytes stay in the source's, which the hierarchy
references ([§13](#13-the-sources-bytes)).

## Layout

| prefix | type | description |
|---|---|---|
| `zarr.json` | group | the HDF5 root group ([§2](#2-the-hierarchy)): its attributes, `_LINKS`, and the declaration with the root's source metadata ([§7.1](#71-groups)) |
| `<path>/zarr.json` | group | an HDF5 group presented at its canonical path ([§2.2](#22-paths)) |
| `<path>/zarr.json` | array | an HDF5 dataset presented at its canonical path ([§3](#3-datasets)), with its source metadata ([§7.2](#72-datasets)) |
| `<path>/c/<coords>`, `<path>/c` | chunk | a chunk of a dataset's array ([§3.2](#32-chunks)): `<path>/c` for a dataset of rank 0 |
| `refkv_source/zarr.json` | group | the source metadata node: present when the input is read as a store ([§8.6](#86-external-files)) and a file it read is empty, its member `empty` ([the source's entries](#table-source)) |
| `refkv_source/file` | object | a file input's bytes, whole: the reference `(0, 0, Z)`, `Z` the file's size, present when `Z` is not 0 ([the source's entries](#table-source)) |
| `refkv_source/objects/<k>` | object | a file read as a store: each file it read that no other entry references whole, and whose size is not 0 ([the source's entries](#table-source)) |

| placeholder | value |
|---|---|
| `<path>` | the object's canonical path ([§2.2](#22-paths)), its link names joined by `/` |
| `<coords>` | the chunk's grid coordinates, in decimal, one key segment each |
| `<k>` | a file's key, escaped ([§13](#13-the-sources-bytes)) |

## 1. Declaration

The root, every dataset's array and every group with source metadata declare the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), and so does `refkv_source` when it has
source metadata ([§13](#13-the-sources-bytes)). Its CMO is:

```json
{
  "uuid": "6c006834-424b-451b-b786-f8c502ec32af",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/hdf5/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/hdf5/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a HDF5 source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"6c006834-424b-451b-b786-f8c502ec32af"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/hdf5/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-hdf5-v<N>/formats/hdf5/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/hdf5/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-hdf5-v<N>/formats/hdf5/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a HDF5 source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

There are no other members. The convention's version is in the URLs, and changes as
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**, says.

## 2. The hierarchy

The hierarchy is the HDF5 file's: the root group is the hierarchy's root, each HDF5 group a
Zarr group, and each dataset a Zarr array, at the same path. Its **target format** is the Zarr v3
convention of hdmf-zarr 0.14 (the hdmf-zarr documentation's "Zarr Storage Specification"),
which hdmf-zarr, zindi and LINDI share: HDF5 attributes are Zarr attributes, links are
`_LINKS`, object references are paths. Nothing in this convention is particular to NWB: an
NWB file's `.specloc` attribute and `/specifications` group are HDF5 objects, and come out as
hdmf-zarr reads them.

### 2.1 Declaration and attributes

A node's attributes are, in this order:

| member | presence | value |
|---|---|---|
| each HDF5 attribute of the object | when presented ([§6](#6-attributes)) | its value as JSON, by its name |
| `_LINKS` | a group with links other than its children's canonical ones ([§2.3](#23-links)) | its links |
| `_DTYPE` | an array of object references ([§5](#5-object-references)) | `"object_reference"` |
| `_REFERENCE_FIELDS` | an array of records with reference members ([§3.3](#33-compounds)) | their names, in member order |
| `zarr_conventions`, `refkv_zarrified` | as [§1](#1-declaration) says | the declaration ([§9](#9-attributes)), with the node's source metadata ([§7](#7-source-metadata)) |

This departs from [§9](#9-attributes) ("Nothing else"): the
source's attributes are not under `refkv_zarrified` but beside it, because for an HDF5 file they
are the target format's metadata, as xarray (for netCDF-4) and pynwb read them. An HDF5
attribute named `zarr_conventions`, `refkv_zarrified`, `_LINKS`, `_DTYPE` or
`_REFERENCE_FIELDS` is not presented (reason `reserved`).

### 2.2 Paths

The **canonical order** of the file's objects is depth first from the root group, each group's
hard links taken in ascending byte order of their names, each object once: an object's
**canonical path** is the first path that reaches it in that order, its link names joined by
`/` (the root's is empty; written `/` followed by it where this document writes an absolute
path). Each object is presented at most once, at its canonical path; every other hard link to it
is a link ([§2.3](#23-links)), and object references name it by its canonical path
([§5](#5-object-references)).

An object is a node only when its link name is a **node name**: valid UTF-8, not empty, not
`.` or `..`, and not starting with `__` (which Zarr v3 reserves); and, at the root, not
`refkv_source` (reason `reserved`). An object whose name is not one is not presented (reason
`name`), nor is anything below it. A link name that is not valid UTF-8 is read as ISO 8859-1
where it is written as text ([§11](#11-source-metadata-as-json),
`Name`).

An object with a symbol table or link info message is a group; one with a data layout message
is a dataset ([§3](#3-datasets)); a named datatype (a committed datatype's object) is not
presented (reason `named_datatype`), nor is any other object (reason `object`). The root object is
the exception: the hierarchy's root is the root group, so a file whose root object is not a group is
rejected ([§8.3](#83-checks)).

### 2.3 Links

A group's `_LINKS` is the list, in ascending byte order of the links' names, of:

- each soft link: `{"name": n, "source": ".", "path": p}`, `p` its path as written (absolute or
  relative; a link that resolves to nothing is listed all the same);
- each hard link that is not its target's canonical path: `{"name": n, "source": ".", "path":
  p}`, `p` the target's canonical path, absolute.

An external link (type 64) is not followed, and is not in `_LINKS`, whose `source` names a Zarr
store: it is in the group's source metadata ([§7.1](#71-groups)). A link of any other type is
listed there too, its file and path `null`.

## 3. Datasets

A dataset is an array when its datatype, layout and filters are among those below; otherwise it
is not presented, with the reason [§7.4](#74-what-is-not-presented) gives.

- **Shape:** the dataspace's sizes (`[]` for a scalar), with a trailing axis of `n` for a
  fixed-length string of `n` bytes. A null dataspace is not presented (`null_dataspace`).
- **Fill value:** the fill value message's value as the data type's JSON fill value (an
  integer's, whether the data type's own or an enumeration's or a compound member's, as a JSON
  integer, exact whatever its magnitude, as Zarr v3 writes it and [§6](#6-attributes) writes an
  attribute's; a float's as [§6](#6-attributes)'s float value, which is Zarr's
  encoding), else the
  data type's zero (`0`, `0.0`, `false`, `""`, a struct's object of its fields' zeros). This
  departs from [§10](#10-arrays)'s fill value 0: an unallocated chunk of an HDF5 dataset reads as
  its fill value. A fill value the data type has no JSON form of is not presented
  (`fill_value`).
- **Dimension names:** when the dataset has a `DIMENSION_LIST` attribute, a sequence of object
  references per axis, that attaches a scale to some axis, an axis's name is the name of the first
  dataset of its sequence, by its link name in the hierarchy ([§2.2](#22-paths)) without a leading
  `_nc4_non_coord_`, and `null` when its sequence is empty or names no object the walk reached. A
  dataset of rank 1 with no such attribute and a `CLASS` attribute of `DIMENSION_SCALE` (a
  **dimension scale**) has its own name, the same way. An **unscaled** dataset, of rank 1 or more,
  not a dimension scale, whose `DIMENSION_LIST` is absent or attaches no scale to any axis, has
  phony names (below). Any trailing axis of a fixed-length string of `n` bytes is `string<n>`,
  `<n>` in decimal, the name xarray gives such an axis; a scalar has no `dimension_names` but for a
  fixed-length string's, `["string<n>"]`. A dataset whose axes this leaves every one `null` has
  no `dimension_names`. So a netCDF-4 file's variables have their dimensions and its coordinate
  variables are arrays named as theirs, which is what xarray reads as coordinates, and xarray
  reads every array of a plain HDF5 file as a variable.
- **Phony names:** an unscaled dataset's axes are named as h5netcdf names them with
  `phony_dims="sort"`, which follows netCDF-C. A group's **members** are the datasets whose
  canonical path ([§2.2](#22-paths)) is in it, presented or not, and the dataset an external link
  of it names, presented or not ([§8.6](#86-external-files)). A group whose link info message has flag bit 0 set
  (it tracks creation order) and whose every link message gives a creation order takes its
  members and its subgroups in that order, as h5py iterates them; any other group in ascending
  byte order of their link names. The hierarchy's groups are taken depth first from the root in
  that order. A group's **dimensions** are, in order:
  1. each member that is a dimension scale, by its name above, of the length of its axis;
  2. for each length, in the order an axis of it first appears among the group's unscaled
     members, as many more as the most axes of that length one unscaled member has, less the
     group's dimension scales of that length, each named `phony_dim_<n>`: `<n>`, in decimal, is the
     number of dimensions of the groups before it and of those before it in its group.

  Members are taken in their order, axes in order. The first axis of a length of an unscaled
  array takes the first of its group's dimensions of that length, the second the second, and so
  on. So axes of one length share a name across a group's arrays but not
  within one, and no two of a group's arrays give one name two lengths, which xarray refuses.
  VirtualiZarr's `HDFParser` names the `k`-th axis of every such dataset `phony_dim_<k>`, which
  gives axes of different lengths one name. Two things h5netcdf counts are not counted here: a
  group the hierarchy does not present, with what is below it, and a dataset that a soft link or
  a second hard link puts in a group.
- **A dimension without a variable:** a dimension scale whose `NAME` attribute is a fixed-length
  string starting `This is a netCDF dimension but not a netCDF variable` is not presented
  (`dimension_only`): netCDF-4 writes it for the dimension alone, and its values are not data.
- **Attributes:** [§2.1](#21-declaration-and-attributes).

### 3.1 Data types

| HDF5 datatype | Zarr `data_type` | codecs before the filters |
|---|---|---|
| fixed-point of 1, 2, 4 or 8 bytes, bit offset 0, full precision | `int8` … `int64`, `uint8` … `uint64` | `bytes`, its byte order as `endian` (none for one byte) |
| bitfield of 1, 2, 4 or 8 bytes, bit offset 0, full precision | `uint8` … `uint64` | as above |
| IEEE binary16, binary32 or binary64 floating-point | `float16`, `float32`, `float64` | as above |
| enumeration of a 1-byte integer whose members are exactly `FALSE = 0` and `TRUE = 1` (h5py's `bool`) | `bool` | `bytes` |
| any other enumeration of an integer | its base's | as its base; the members in source metadata |
| compound of the kinds above (nested compounds included), packed: its members in offset order tile its size, each multi-byte member of one byte order | the zarr-extensions `struct`, its fields in offset order, each named as the member (valid UTF-8, unique) | `bytes` with that byte order (`little` when every member is one byte) |
| compound with variable-length string, fixed-length string or object reference members, packed, its other members of the kinds above but compounds | a `struct` of records ([§3.3](#33-compounds)) | `bytes`, `little` |
| fixed-length string of `n` bytes | `uint8`, with a trailing axis of `n` | `bytes` |
| variable-length string (class 9, type 1), ASCII or UTF-8 | `string` | `vlen-utf8` ([§4](#4-variable-length-strings)) |
| object reference (class 7, type 0, 8 bytes) | `string` | `vlen-utf8` ([§5](#5-object-references)) |

Any other datatype is not presented (`datatype`): time, opaque, array, and variable-length
sequences; region references and the revised references of datatype version 4; integers with
padding bits and floats that are not IEEE; compounds with a gap, two byte orders, or members of
other kinds.

**Filters.** A chunked dataset's filters, in pipeline order, are codecs after `bytes`, `s` the
datatype's size and `cd` the filter's client data values:

| filter | codec |
|---|---|
| deflate (1) | `{"name": "numcodecs.zlib", "configuration": {"level": 1}}` |
| shuffle (2) | `{"name": "numcodecs.shuffle", "configuration": {"elementsize": s}}` |
| Fletcher32 (3), last in the pipeline | none: each reference ends before the checksum ([§3.2](#32-chunks)), which stays in the source |
| LZF (32000) | `{"name": "imagecodecs_lzf", "configuration": {"header": false}}` |
| Blosc (32001) | `{"name": "blosc", "configuration": {"cname": c, "clevel": cd[4], "shuffle": h, "typesize": s, "blocksize": 0}}`, `c` the name of compressor `cd[6]` (`blosclz`, `lz4`, `lz4hc`, `snappy`, `zlib`, `zstd`), `h` of shuffle `cd[5]` (`noshuffle`, `shuffle`, `bitshuffle`); without those values, 5, `shuffle` and `blosclz`, the filter's defaults. A Blosc frame says how it was made, so these values do not change what decodes |
| LZ4 (32004) | `{"name": "imagecodecs_lz4h5"}` |
| bitshuffle (32008), `cd[4]` 0 or 2 | `{"name": "refkv.h5_bitshuffle", "configuration": {"elementsize": s, "block_size": b, "compression": x}}` ([§3.4](#34-the-codec-refkvh5_bitshuffle)), `b` `cd[3]`, or when that is 0 its default there, and `x` `none` for 0, `lz4` for 2 |
| zstd (32015) | `{"name": "zstd", "configuration": {"level": cd[0], "checksum": false}}` |

A dataset with any other filter, Fletcher32 anywhere but last, or client data values outside these
is not presented (`filter`). Strings, references and records have no filters in the hierarchy:
their chunks are written as [§4](#4-variable-length-strings), [§5](#5-object-references) and
[§3.3](#33-compounds) say, which the profile can only do through deflate, shuffle and Fletcher32
([§8.2](#82-reading)), so with any other filter they are not presented (`filter`).

### 3.2 Chunks

By the dataset's layout and data type:

| storage | chunk shape | chunks |
|---|---|---|
| **contiguous**, allocated | contiguous values ([§12](#12-source-values-as-arrays)), cut with the limit 2^20 bytes, the element the datatype's (a byte for a fixed-length string) | one range of source 0 each; an edge chunk's padding a range of the zero data source, or the chunk copied with its padding when its reference would not fit in a payload ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), as the FITS profile's |
| **contiguous**, unallocated (its address undefined), or of size 0 | the shape (each size at least 1) | none: the array reads as its fill value |
| **compact** | the shape (each size at least 1) | one chunk, the range of source 0 of the data in the layout message; none for a size of 0 |
| **chunked** | HDF5's chunk shape (and the trailing axis) | one per allocated HDF5 chunk, its range of source 0 as the file stores it, without its checksum (HDF5 stores edge chunks whole, as Zarr does); an unallocated chunk has none |

The chunk key of grid coordinates `x` is `<path>/c/<x0>/<x1>/…`, `<path>/c` at rank 0; with a
trailing axis, its coordinate is 0. A chunked dataset whose partial edge chunks are stored unfiltered
(layout flag bit 0) is not presented (`edge_chunks`). A contiguous or compact dataset whose storage
is not its elements' size is not presented (`size`).

**Fletcher32.** With Fletcher32 in the pipeline, a chunk's range ends 4 bytes early, unless the
chunk's filter mask has Fletcher32's bit set, which means it has no checksum. A chunk of at most 4 bytes
with a checksum is not presented (`filter_mask`).

**Filter masks.** An optional filter that cannot shrink a chunk leaves it as it was and sets the
filter's bit in the chunk's filter mask, as h5py's LZF and deflate do for small or incompressible
chunks. An array has one list of codecs, so such a chunk is given the form that filter's codec
reads, literals around the range of its stored bytes `R` (without a checksum), which copies none of them:

| filter skipped | the chunk's parts |
|---|---|
| deflate | a zlib stream ([RFC 1950](https://www.rfc-editor.org/rfc/rfc1950)): the literal `78 01`, for each run of at most 65535 bytes of `R` in turn a stored block's header ([RFC 1951](https://www.rfc-editor.org/rfc/rfc1951), section 3.2.4) and the run, then the literal Adler-32 of `R`, big-endian. The profile reads `R` for it: such chunks of a dataset of more than 2^26 bytes in all refuse the input ([§8.3](#83-checks)) |
| LZF | for each run of at most 32 bytes of `R` in turn a literal control byte, the run's length less 1, and the run, for `R` of at most 2^16 bytes |
| zstd | a frame ([RFC 8878](https://www.rfc-editor.org/rfc/rfc8878)): the literal magic number, the descriptor `E0` and `R`'s length (8 bytes, little-endian), then for each run of at most 2^17 bytes in turn its raw block's 3-byte header and the run |
| LZ4 | the literal `R`'s length (8 bytes, big-endian) and twice more (4 bytes, big-endian; a block stored when its length is the block size), then `R` |
| Blosc | c-blosc's 16-byte header of a copied chunk (format 2, codec version 1, flags 2, the datatype's size, then `R`'s length twice and that plus 16, each 4 bytes little-endian), then `R` |

The chunk's filter mask MUST have exactly one of these filters' bits set beside Fletcher32's, and `R`
MUST be the chunk's byte count. A dataset with a chunk for which either fails, or past the limits
above, is not presented (`filter_mask`): a chunk shuffle or bitshuffle skipped, which no literal
can turn into its output, or one with two bits set.

A virtual dataset (layout class 3, `layout`) is not presented: its data is not in the file. One with
an external data files message has its data in the files it names, and is presented when they are
beside the file ([§8.6](#86-external-files)); otherwise it is not (`external_storage`).

### 3.3 Compounds

A compound with a string or reference member is presented as hdmf-zarr writes one, a `struct`
whose fields are its members in offset order, each:

- a fixed-size member: its data type ([§3.1](#31-data-types)), little-endian;
- a string or object reference member: `{"name": "fixed_length_utf32", "configuration":
  {"length_bytes": 4L}}`, `L` the most code points of its texts, at least 1: a string's text
  (a variable-length string's heap object, a fixed-length string's bytes to its first NUL, read
  as UTF-8 or else ISO 8859-1), a reference's canonical path (empty for a null reference or one
  to no object of the walk).

The array has `_REFERENCE_FIELDS`, the reference members' names, when it has any. Its chunks are
**bytes entries**, the records written whole: the array is cut as contiguous values with the
record's size as the element and the limit 2^20 bytes, and each chunk is its records' bytes
(fixed-size members little-endian, texts as UTF-32LE padded with zero code units to `L`),
padded with zero bytes. This copies the records' values into the archive, the one departure
from "Structure only" ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): no range of the file
holds UTF-32 paths, and hdmf-zarr reads no other form. NWB's
`TimeSeriesReferenceVectorData` (a trials table's `timeseries` column) is such a compound.

### 3.4 The codec `refkv.h5_bitshuffle`

`refkv.h5_bitshuffle` decodes a chunk of HDF5's bitshuffle filter (32008), used by DECTRIS detectors
with LZ4, in the framing that [`bshuf_h5filter.c` and `bitshuffle_core.c`](https://github.com/kiyo-masui/bitshuffle/tree/master/src)
write and [DECTRIS's `compression.c`](https://github.com/dectris/compression/blob/main/src/compression.c)
reads. No other codec does: `imagecodecs_bitshuffle` handles neither its blocks' framing nor LZ4. It has
no encoder. Its configuration:

| member | type | value |
|---|---|---|
| `elementsize` | integer | the bytes of an element, `e` |
| `block_size` | integer | the elements of a block, `b`, a multiple of 8. When the filter gives 0, its default: `floor(8192 / e)` less that modulo 8, at least 128 |
| `compression` | string | `none`, or `lz4` |

A chunk of `n` elements is cut into `floor(n / b)` blocks of `b` elements, one more of the elements
left, less those modulo 8, and at the end the `n mod 8` elements left, as they are.

- **`none`:** the chunk is its blocks in turn, then the elements left.
- **`lz4`:** the chunk starts with its decoded length in bytes (8 bytes, big-endian) and the block size in
  bytes (4 bytes, big-endian), which govern `n` and `b`; each block is its compressed length (4 bytes,
  big-endian) and an [LZ4 block](https://github.com/lz4/lz4/blob/dev/doc/lz4_Block_format.md) that
  decompresses to all its bytes, and then come the elements left. A decoded length of 0 is an empty chunk.

A block of `m` elements holds `8e` rows of `m / 8` bytes each: bit `i` of byte `j` of element `k` is
the bit `k mod 8`, counting from the least significant, of byte `floor(k / 8)` of row `8j + i`.

A chunk that does not end where its framing says, or whose block size is not a multiple of `8e` bytes,
is an error of the decoder.

## 4. Variable-length strings

A variable-length string dataset holds 16-byte elements: a length, a global heap collection's
address and an object index. Each string is that object's data, a run of the file's bytes. The
array's chunks are cut as contiguous values with the element 32 bytes and the limit 2^16, so at
most 2048 strings a chunk, and each chunk is the **reference** of the `vlen-utf8` encoding of its
strings:

- a literal of the chunk's string count, 4 bytes little-endian;
- for each string in order, a literal of its length, 4 bytes little-endian, then, when the
  length is at least 1, the range of source 0 of its heap object's data;
- for each element past the array's edge, a literal of length 0;
- each literal joined to the literal before it.

A string of length 0, or whose collection address is 0 or undefined, is empty. No string is
copied: the elements (the dataset's storage, its chunks decoded when it is chunked) are read
as structure, as are the collections they name. A string's bytes are UTF-8 by its datatype's
character set (ASCII being a subset); a string that is not valid UTF-8 is an error of the
reader that decodes it, not of the profile, which never reads it.

## 5. Object references

An object reference is an object header's address. It is presented as the object's canonical
path, absolute (`/general/extracellular_ephys/electrodes`), the empty string for a null
(undefined or 0) address or one that is no object of the walk:

- a dataset of references is a `string` array with the attribute `_DTYPE: "object_reference"`,
  cut as contiguous values with the element 16 bytes and the limit 2^20; its chunks are **bytes
  entries**, the `vlen-utf8` encoding of their paths (a count, then each path's length and
  UTF-8 bytes, the elements past the edge empty). The paths are derived from the file's
  structure (addresses and the walk), as a dataset layout's coordinates are derived from a
  header ([mrc-dataset.md §3](../mrc-dataset/spec.md#3-coordinates)), not copied;
- a reference attribute is `{"_REFERENCE": {"source": ".", "path": p}}`, `null` for a null
  reference.

## 6. Attributes

Each attribute of a presented object is a member of its node's attributes, in ascending byte
order of the attributes' names, its value as JSON
([§11](#11-source-metadata-as-json); what is recorded under two names that read alike is left
unspecified there, **Names from the source**):

| datatype | JSON |
|---|---|
| an integer, a bitfield | a JSON integer, exact whatever its magnitude ([`Integer`](#type-integer)) |
| an IEEE float | a **float value**: the Zarr v3 fill value of the value in the float data type of its size (below) |
| h5py's `bool` | `true` or `false` |
| another enumeration | its integer |
| a fixed-length string | its text to its first NUL (and, space-padded, without trailing spaces) |
| a variable-length string | its heap object's text; `""` for an empty one |
| an object reference | [§5](#5-object-references) |
| a compound | an object of its members' values, by name |

**On a dataset named by its dimension scales** ([§3](#3-datasets): its `DIMENSION_LIST`, or
itself a dimension scale), an attribute that is an array of one
element is that element's value, as netCDF-4 reads such an attribute: netCDF-4 writes its
numbers so, and xarray takes `scale_factor` for a list otherwise.

**`_FillValue`.** On a dataset of an integer or IEEE float datatype, an attribute named `_FillValue`
of one integer or float, a scalar or an array of one element, is the form xarray's Zarr backend
reads a member of that name in: for an integer dataset the integer, exactly, whatever its
magnitude (a float's value when it is an integer, any other keeping the table's form; an integer
the dataset's type does not have too, which xarray reads as it is), and for a float dataset the Base64 of the
8 little-endian bytes of the value as a binary64. Every other attribute of netCDF-4's, such as
`scale_factor`, keeps the table's form. The attribute's bytes stay in the source's.

A **float value** is the encoding Zarr v3 gives a fill value of the data type `float16`,
`float32` or `float64` of the float's size
([Zarr v3 data types, permitted fill values](https://zarr-specs.readthedocs.io/en/latest/v3/data-types/index.html#fill-value-list)),
written so:

- a finite value but −0 is a number, its value in binary64 (exact);
- +∞ and −∞ are `"Infinity"` and `"-Infinity"`;
- the NaN Zarr names `"NaN"` (sign 0, the mantissa's high bit alone set: `0x7e00`,
  `0x7fc00000`, `0x7ff8000000000000`) is `"NaN"`;
- −0 and every other NaN are `"0x"` and the value's bits as an unsigned integer, 2 × size
  lowercase hexadecimal digits, most significant first (`"0x7fc00001"`, `"0x8000000000000000"`).

This departs from [§11](#11-source-metadata-as-json)'s `Float`,
which keeps no NaN's bits: these are the source's own attributes, and the encoding is the one
Zarr readers already decode for a fill value. **A reader decodes it so:** the value of an
attribute whose described datatype ([§7.2](#72-datasets)) is of class `float`, and of each
`float` member of a compound attribute, is a value of that data type, decoded as a Zarr v3
fill value of it: `"NaN"` there is a NaN, never text. A string attribute is told apart by its
described datatype (`string`, `vlen_string`), and reads as its text whatever it holds. A reader
that hands such attributes to code expecting numbers (hdmf-zarr's, for pynwb) decodes them
first; one that does not gives the strings, which pynwb refuses where its schema asks for a
number.

A scalar dataspace gives the value, a simple one nested arrays by its sizes, and a null
dataspace `null`. Any other datatype, an attribute with a shared datatype or dataspace
(`shared`), and a string whose heap object cannot be read, are not presented.

**Budget.** A node's attributes may take 2^16 bytes, each counted as its value's JSON size plus
its name's length plus 4. Past that, the largest are left out (`budget`), the first in name
order of equal ones, until the rest fit.

## 7. Source metadata

Everything else the file holds is in its bytes, which the hierarchy references at
`refkv_source/file`, or, for a file read as a store, its files' under `refkv_source/objects/`
([§13](#13-the-sources-bytes)).

### 7.1 Groups

A group's `hdf5` member:

| member | presence | value |
|---|---|---|
| `address` | required | its object header's address |
| `superblock` | the root's | the superblock's version |
| `user_block` | the root's, when the file has one | the user block's size ([§8.2](#82-reading)) |
| `siblings` | the root's, of a file read as a store | every sibling's key ([§8.6](#86-external-files)) |
| `external` | the node an external link presents | `{"file", "path"}`: the key and path the link named |
| `attributes` | when it has attributes | each attribute's HDF5 datatype, described (below) |
| `unpresented_attributes` | when some are not presented | each one's reason, by name |
| `unpresented` | when some children are not presented | each child's reason ([§7.4](#74-what-is-not-presented)), by link name |
| `external_links` | when it has any | `[{"name", "type", "file", "path"}]`, in link name order: the file name and path of an external link (type 64; `null` for another type), as text |

### 7.2 Datasets

A dataset's array's `hdf5` member: `address`; `datatype`, its HDF5 datatype described;
`maxshape` when the dataspace has maximum sizes (`null` for unlimited); `layout` (`compact`,
`contiguous`, `chunked`); for a chunked one `chunks`, its HDF5 chunk shape, and `index`
(`btree1`, `single`, `implicit`, `fixed_array`, `extensible_array`, `btree2`); `filters`, the
filter identifiers, when it has any; `fill_value`, the fill value message's bytes in base64,
when defined; `external_storage`, for a dataset in external files, its ranges
([§8.6](#86-external-files)); and `attributes` and `unpresented_attributes` as a group's.

A **described datatype** is an object with `class` (`integer`, `float`, `time`, `string`,
`bitfield`, `opaque`, `compound`, `reference`, `enum`, `vlen_string`, `vlen_sequence`,
`array`) and `size`, and by class: `order`, `signed`, `offset`, `precision` (integers and
bitfields); `order`, `ieee` (floats); `padding`, `charset` (strings); `tag` (opaque);
`members`, each `{"name", "offset", "datatype"}` (compounds); `kind` (`object`, `region`,
`other`); `base` and `members`, by name (enumerations); `base` (sequences); `dims` and `base`
(arrays).

### 7.4 What is not presented

| reason | what |
|---|---|
| `name` | a link name that is not a node name ([§2.2](#22-paths)) |
| `reserved` | a root link `refkv_source`; an attribute named as a member the hierarchy writes |
| `named_datatype`, `object` | a named datatype; an object that is neither a group nor a dataset |
| `datatype` | a dataset's or attribute's datatype outside [§3.1](#31-data-types) or [§6](#6-attributes) |
| `filter`, `filter_mask`, `edge_chunks` | a filter outside [§3.1](#31-data-types)'s, or a dataset of strings, references or records with one beyond deflate, shuffle and Fletcher32; a chunk with no form its codecs read ([§3.2](#32-chunks)); unfiltered partial edge chunks |
| `layout`, `external_storage`, `dimension_only`, `null_dataspace`, `size`, `fill_value` | [§3](#3-datasets) |
| `external_reference` | an object or attribute an external link reaches that names paths of its own file ([§8.6](#86-external-files)) |
| `shared` | an attribute with a shared datatype or dataspace |
| `budget` | an attribute past its node's budget |

Every byte of an object not presented is in the source's bytes, which the hierarchy references, so
the hierarchy loses none of the file: what it does not present it records.

# Part 2. The profile

The HDF5 profile of [spec/zarrify.md](../../spec/zarrify.md) is [§8](#8-hdf5-profile) of this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 8. HDF5 profile

**Signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/hdf5/profile.json](../../formats/hdf5/profile.json)): bytes 0–7 of `H` are the HDF5 signature
`89 48 44 46 0D 0A 1A 0A`.

**Late signature**: for an offset `b` of 512, 1024, 2048 and so on, doubling, the 36 bytes of `L` at
`b` are a superblock of a user block's file: the HDF5 signature, then byte 8 a version of 0, 1, 2 or
3, the sizes of addresses and of lengths both 8, and the base address `b`, at the places of
[ims.md §7.1](../ims/spec.md#71-hdf5-structures). The base address tells this from an HDF5 file that a file
of another kind holds at such an offset, such as the first member of a tar file, whose base address
is 0.

### 8.1 Choosing the profile

The profile reads the root group's links first. When the root group has a link `DataSet` (hard,
or soft through hard links) to a group with a link `ResolutionLevel 0`, the file is an Imaris
file: the IMS profile reads it ([ims.md §7](../ims/spec.md#7-ims-profile); its registry entry's
`chosen_by` is `hdf5`), from its first bytes, and the output is that profile's. Otherwise, when
the root group has a link `Channels` to a group whose links, at least one, are each named
`Channel_<n>`, the file is taken for a Janelia H5J file: this profile reads it, then the H5J
profile reads its channels and the output is that profile's, unless the file fails one of that
profile's checks ([h5j.md §8.1](../h5j/spec.md#81-choosing-the-profile), [§8.3](../h5j/spec.md#83-checks); its
`chosen_by` is `hdf5` too). Otherwise this
profile reads it. A store run ([§8.6](#86-external-files)) takes no file for an H5J file. A file named as the IMS or H5J
profile's input is read by that profile alone, and one named as this profile's by this profile
alone, an Imaris or H5J file too: the root group's links are then not tested
([spec/zarrify.md §1.7](../../spec/zarrify.md#17-named-inputs-and-layouts)).

### 8.2 Reading

The profile reads HDF5 by the subset of
[ims.md §7.1](../ims/spec.md#71-hdf5-structures)–[§7.6](../ims/spec.md#76-attributes) and the structures of
[ims.md §7.9](../ims/spec.md#79-source-metadata-structures), extended:

- **A user block.** The superblock is at offset 0 when bytes 0–7 are the signature; otherwise at the
  first offset `b` of the late signature ([§8](#8-hdf5-profile)), tested to the end of the file.
  No such offset rejects the input. Every address is relative to `b`: the byte at address `a` is
  the byte at offset `b + a`, and a range of source 0 is such an offset. The bytes before `b` are not
  read.
- **Data layouts** of classes 0 (compact) and 1 (contiguous) and 2 (chunked, with any fill
  value) are read for every dataset; class 3 (virtual) is recognized and not read further, and the
  external data files message (type 0x07) is read as [§8.6](#86-external-files) says.
- **Datatypes** of every class (versions 1 to 5) are decoded whole, however deep they nest: a
  compound's members, an enumeration's members and values, an array's dimensions, a sequence's
  base; the revised references of version 4 are recognized and not decoded. A datatype message
  that does not decode rejects the input ([§8.3](#83-checks)).
- **Soft links in symbol tables:** a symbol table entry of cache type 2 is a soft link, its value
  the local heap's NUL-terminated text at the scratch pad's first 4 bytes (its object header
  address is not read).
- **External links:** a link message of type 64's value is a byte of version and flags, then
  the file name and the path, each NUL-terminated.
- **The storage of strings, references and records** (contiguous: the bytes at its address;
  compact: the layout message's data; chunked: each allocated chunk, its checksum dropped
  (Fletcher32), inflated (deflate) and unshuffled (shuffle) by the filters its mask does not skip,
  its elements placed by the chunk's grid coordinates, unallocated ones zero) and the global heap collections their strings name
  ([ims.md §7.9](../ims/spec.md#79-source-metadata-structures)); a collection that cannot be read has
  no objects.

**The walk** reads every object that hard links reach from the root group, by level: each
level's objects (each object header, a group's links, the attributes, a dataset's messages and
chunk index, as the IMS walk's `visit`, [formats/ims/source-model.md](../ims/source-model.md#the-walk)) in one round, until
a level is empty. Then each object is read again in canonical order by the rules above, which
reject; then the storage of strings, references and records; then the collections.

### 8.3 Checks

A zarrifier MUST reject the input when a rule of [§8.2](#82-reading)'s subset fails for a
structure the walk reaches, the message prefixed with the object's canonical path (`/units/spike_times: chunk [3]
lies outside the file`): its header, a group's links, its attributes, a dataset's messages and
chunk index, and the storage of a presented dataset of strings, references or records. Besides:

- **The root:** the superblock's root object MUST be a group ([ims.md §7.3](../ims/spec.md#73-groups-and-links)).
  One of any other kind, a dataset or a named datatype among them, rejects the input
  (`/: object at n is not a group`, `n` its address).
- **Strings:** each element of a presented string dataset of length at least 1, with a
  collection address other than 0 and undefined, names a collection that was read
  (`<path>: element k names no global heap collection`), an object it holds (`… names no object
  of its collection`), whose data is the element's length (`… is n bytes long, its heap object
  m`).
- **Datatypes:** the datatype message of every dataset and attribute the walk reaches MUST
  decode: of a class 0 to 10 (`unsupported datatype class n`) and a version 1 to 5
  (`unsupported datatype message version n`), its fields within the message (`a datatype runs
  past its message`, `a datatype member's name runs past its message`), its members, bases and
  elements nested at most `hdf5.max_datatype_depth` levels below it (below), and no member
  of a version 1 compound with dimensions (`a compound member with dimensions (datatype
  version 1)`).
- **Attributes:** an attribute's data lies within its message (`attribute <name>: its data runs
  past its message`).
- **Data:** a contiguous dataset's data lies within the file.
- **Rounds:** the run reads in rounds, each round the reads that what was read so far calls for,
  all at once; an input that needs more than 4096 rounds is rejected, the budget `hdf5.max_rounds`
  (`budget: more than 4096 rounds of dependent reads (limit "hdf5.max_rounds")`).
- **Budgets**, each named `hdf5.<key>`, which a caller raises
  ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)), its message ending ` (limit
  "hdf5.<key>")`: at most 131072 objects (`hdf5.max_objects`; `budget: more than 131072
  objects`); no object more than 64 links deep (`hdf5.walk_depth`; `budget: objects more than 64
  links deep`); at most 2^26 bytes of a dataset's chunks that deflate skipped, which the profile
  reads for their Adler-32s ([§3.2](#32-chunks); `hdf5.max_skipped_bytes`; `budget: the chunks
  deflate skipped of a dataset are more than 67108864 bytes`); and the HDF5 reader's, which bound
  the structures it reads for every profile that reads HDF5 ([ims.md §7](../ims/spec.md#7-ims-profile)
  among them): at most 1000 blocks of an object header (`hdf5.max_header_blocks`; `budget: an object
  header of more than 1000 blocks`), no version 2 B-tree more than 16 levels deep
  (`hdf5.max_btree2_depth`; `budget: a version 2 B-tree more than 16 levels deep`), and no datatype
  nested more than 16 levels deep (`hdf5.max_datatype_depth`; `budget: datatypes nested more than 16
  levels deep`); a structure past one refuses the input wherever the walk reads it; and the
  [layout plugin](../../docs/layout-plugins.md) `refkv.experimental-virtualizarr`'s, which presents
  a node at each path a link reaches it by: no presentation, links followed, of more than 8 times
  the work of presenting the file's own nodes and parsing its links' paths, or of 2^23 units where
  that is more (`hdf5.layout_work`), and no link presenting a node more than 64 groups deep, or
  than the file's own nodes where they are deeper (`hdf5.layout_depth`; `budget: a link that
  presents an HDF5 node more than 64 groups deep`, then `, and deeper than the file's own nodes,
  <m> groups deep` where they are deeper, their depth, past which the limit is raised); the
  references
  ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)).
- **Elements read:** the profile reads the elements of every dataset of strings, references or
  records whose elements it decodes, in canonical order, presented or not
  ([§8.7](#87-the-description)). A dataset of more than 2^26 bytes refuses the input
  (`hdf5.max_storage_bytes`; `budget: a dataset of strings or references of more than 67108864
  bytes`), as do more than 2^20 strings in the string datasets read so far (`hdf5.max_strings`;
  `budget: more than 1048576 strings`) or presented in all; raised, the dataset is read, where one
  buffer of the platform holds its bytes (a 32-bit platform's may not), and otherwise rejected (`a
  dataset of strings or references of <n> bytes, more than one buffer holds`).

A node's attributes take at most 2^16 bytes ([§6](#6-attributes), **Budget**), an output rule.

No datatype that decodes, and no filter or layout, rejects the input: [§7.4](#74-what-is-not-presented)
records those the profile does not present.

### 8.4 Chunk references

<a id="type-hdf5chunk"></a>**`Hdf5Chunk`**, a chunk of a dataset's array:

| storage | parts |
|---|---|
| contiguous | the range of source 0, then its zero padding (a range of the zero data source) for an edge chunk; or bytes, the range's and the padding, when that would not fit in a payload |
| compact | the range of source 0 of the layout message's data |
| chunked | the range of source 0 of the chunk, as stored without its checksum, with the literals of [§3.2](#32-chunks)'s **Filter masks** for a chunk an optional filter skipped |
| strings | literals and ranges of source 0 ([§4](#4-variable-length-strings)) |
| references, records | bytes ([§5](#5-object-references), [§3.3](#33-compounds)) |

### 8.5 Summary

Both implementations print `objects` (the walk's), `groups` and `arrays` (presented),
`unpresented` (a count by reason), `strings` and `references` (elements presented), `links`
(`soft`, `hard` and `external` counts), `chunks` (the allocated chunks of the presented chunked
datasets), `rounds`, and for a file whose root has `neurodata_type = "NWBFile"`, `nwb`: its
`nwb_version` and the namespaces cached under `.specloc`'s group, each with its versions.

### 8.6 External files

An external link (link type 64) and the external data files message (type 0x07) name other files.
Such a file is a sibling ([spec/zarrify.md §1.9](../../spec/zarrify.md#19-sources-beside-the-input)). A name
may dangle, as HDF5 itself lets one: its link or dataset is recorded in place of being presented,
with nothing rejected.

| what | it says |
|---|---|
| form | on demand: a file with a name that takes the steps below is a file read as a store, any other a file input |
| names | written: an external link's file name, and each slot's name in the local heap the message gives. Neither percent-encoding nor Windows paths apply, `..` is not allowed, and case is kept. A name that a step rejects, such as an absolute path, stays recorded |
| probes | one batch, of every key the file names, after the walk and its checks. All are optional: a link whose file is absent stays in `external_links`, and a dataset any of whose files is absent or too short is `external_storage`. A host that can open no file beside the input finds each one absent |
| identity | the format records nothing that says which files belong together, so the profile checks what it can: that each range lies within its object |
| order | first use |
| reads | the structures of a file a link names, as for the named file ([§8.2](#82-reading)); a file that only external storage names is not read, and is referenced |

The parser does not know the named file's own name in a file run, so a file whose only external link
names itself is read as a store, and the link is followed as any other.

**External links.** What a link names is presented at the link's path: the nodes of the found file
at and below the link's path in that file, with the file's attributes, codecs and ranges, in their
own object. One level is followed: the external links and external storage of a file a link names
stay recorded. A file that does not read as HDF5 ([§8.3](#83-checks)), or that is an Imaris file
([§8.1](#81-choosing-the-profile)), and a path it does not present, leave the link recorded. The
file is read within the caller's limits, and a budget its reading or its hierarchy passes refuses
the input, naming it ([§8.3](#83-checks), [spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits));
raised, the link is followed. Of a file that reads, one whose hierarchy rejects it leaves the link
recorded.
References and hard and soft links name paths of the found file, which the hierarchy does not hold,
so that a dataset of object references or a compound with a reference member is not presented, nor
is an attribute `_LINKS` or an attribute holding a reference: each is recorded as
`external_reference`.

**External storage.** A dataset of a fixed-size datatype and contiguous layout whose slots give its
every byte is presented, with `external_storage` in its `hdf5` member: `[[key, offset, length], …]`,
the ranges in the data's order. A slot's name is a key beside the input, where HDF5 itself looks from the
working directory unless a prefix is set. The slots are read in order, each giving the bytes at its offset in its
file, a size of 2^64 − 1 the rest of the data. The chunks are cut as a contiguous dataset's are
([§3.2](#32-chunks)), with the data numbered from 0 across the slots, so that a chunk across two
slots is a reference of two ranges, and an edge chunk's padding is a range of the zero data source.

### 8.7 The description

This section is not part of the convention: nothing it specifies is written in an output. The
parser returns, beside the IR, a **description** of the file: what it found of the source, for a
projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). It holds none of an output's
decisions: which objects are nodes and why the others are not ([§7.4](#74-what-is-not-presented)),
the arrays' Zarr data types, codecs, fill values and dimension names ([§3](#3-datasets)), and the
attributes presented within their budget ([§6](#6-attributes)) are the projection's. It is a JSON
object with these members:

| member | value |
|---|---|
| `superblock` | the superblock's version |
| `user_block` | the bytes before the superblock ([§8.2](#82-reading)), 0 for none |
| `objects` | each object a path reaches, in canonical order ([§2.2](#22-paths)) |

An entry of `objects` has these:

| member | value |
|---|---|
| `address` | its object header's address |
| `segments` | the link names of its canonical path, each a text value ([§11](#11-source-metadata-as-json)) |
| `kind` | `group` (it has a symbol table or a link info message), else `dataset` (a layout message), else `named_datatype` (a datatype message), else `object` |
| `attributes` | each attribute, in ascending byte order of its name: `name`, then `shared`, true, for one whose datatype or dataspace is shared; or `datatype`, described as [§7.2](#72-datasets) describes one, `type`, its datatype message in hexadecimal, `dims`, null for a null dataspace, `value`, its JSON value ([§6](#6-attributes)), absent where its datatype has none, and, for one of one element, `data`, its bytes in hexadecimal; or `error`, why it does not read |
| `links` | a group's links, in ascending byte order of their names: `name`, a text value, then `soft`, the path a soft link gives; `hard`, the address of a hard link's object; or `type`, `file` and `path`, another link's type and an external link's file name and path ([§8.6](#86-external-files)), else null |
| `link_order` | a group that tracks its links' creation order: each link's place in it, by name |

and a dataset has these besides:

| member | value |
|---|---|
| `dims` | its dataspace's dimensions, none (`[]`) for a null dataspace, whose `layout` is `null` |
| `error` | why its messages do not read; a dataset with one has none of the members below but `unread` |
| `datatype`, `type` | its datatype, described, and its message in hexadecimal: a committed datatype's message where the dataset's is shared |
| `maxdims` | its dataspace's maximum dimensions, when it has them, null for unlimited |
| `layout` | `compact`, `contiguous`, `chunked`, `null` (a null dataspace) or `virtual` |
| `filters` | its filter pipeline: each filter's `id` and client data `values` |
| `fill` | its fill value message's value, when it defines one, in hexadecimal |
| `chunk`, `grid`, `index`, `raw_edges` | a chunked dataset's chunk dimensions, the grid of its chunks, its chunk index ([§7.2](#72-datasets)'s names), and whether its edge chunks are unfiltered |
| `external` | a dataset with an external data files message: its data's ranges in its files, `[key, offset, length]` each, in the data's order, or null unless every file is found and holds its range ([§8.6](#86-external-files)) |
| `storage` | compact: the `offset` and `length` of the layout message's data. Contiguous: `address`, null for unallocated data, `offset`, its offset in the file, `length`, and `outside`, true for data past the file's end. Chunked: `count`, its allocated chunks, `shortest`, the size of the smallest one no filter skipped, and `masked`, each chunk a filter skipped (a filter mask other than 0): `index`, its grid coordinates in row-major order, `size`, `mask`, and `adler`, the Adler-32 of its bytes where deflate alone skipped it ([§3.2](#32-chunks)). And `element`, the IR element of its chunks or contiguous data ([formats/hdf5/source-model.md](source-model.md)), where the IR holds one, and in a store run `object`, its file's object |
| `dimension_scale` | the dataset's `CLASS` and `NAME`, each where it is a fixed-length string attribute, to its first NUL |
| `dimension_list` | its `DIMENSION_LIST` attribute: `counts`, the number of scales each entry attaches, null when its data is not whole entries, and `scales`, each axis's scales by address, an axis whose scales do not read null, itself null unless the attribute is one object reference sequence an axis; or `unread`, true, where the attribute does not read |
| `values` | a dataset whose elements the parser decodes: one of variable-length strings, object references or a compound with string or reference members, with no external data files, in as many bytes as its elements, compact, contiguous, or chunked with only deflate, shuffle and Fletcher32 (last) and whole edge chunks. Strings: `spans`, each one's offset and length in the file in turn, `0, 0` for an empty one, and `count`; references: `paths`, each one's object's canonical path; records: `elements`, their bytes in hexadecimal, and `texts`, each string or reference member's texts in turn, a fixed-size member's none, in the order [§3.3](#33-compounds) takes the members. Or `invalid`, why a string does not read ([§8.3](#83-checks)) |
| `unread` | why its elements, or the chunks deflate skipped, do not read |

The projection rejects the input for an `error`, `unread` or `invalid` only of an object it
presents, and for an attribute's `error` only of a node, as [§8.3](#83-checks) says. A store run's
description ([§8.6](#86-external-files)) is `named_key`, the named file's key; `siblings`, the
keys found beside it; `files`, the description of each file read, by key; and, read from a listed store,
`ignored`, the keys the listing ignored ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)), in ascending order
of their UTF-8 bytes, absent when there are none.

The parser still reads to the convention's needs: it decodes the elements of the datasets that
[§3.1](#31-data-types) presents as strings, references and records, and reads the Adler-32 that
[§3.2](#32-chunks)'s literals need.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 9. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in this
convention, every dataset's array, every group with source metadata, and `refkv_source` when it
has source metadata ([§1](#1-declaration)). A node that declares it has, in its attributes, the
members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on any other node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "hdf5", "version": N, "source": {"url": "<U>"}, "hdf5": S}
```

and on any other node `{"hdf5": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§7](#7-source-metadata) specifies: what the file holds
for that node, translated by [§11](#11-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"hdf5"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"hdf5"` | object | required | `S`, the root group's source metadata ([§7.1](#71-groups)) |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"hdf5"` | object | required | `S`, the node's source metadata, which has at least one member: a group's ([§7.1](#71-groups)), a dataset's array's ([§7.2](#72-datasets)), or `refkv_source`'s, its member `empty` ([§13](#13-the-sources-bytes)) |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the source: of the file for a file input, and, for a file read as a store ([spec/zarrify.md §1.8](../../spec/zarrify.md#18-files-read-as-stores), [§8.6](#86-external-files)), the named file's object URL |
| `size` | integer | optional | `Z`, the file's size in bytes, after `url`: present for a file input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and absent for a file read as a store ([§13](#13-the-sources-bytes)) |

There are no other members. The property holds no time and nothing about the program that made
the hierarchy, so that two conforming producers make equivalent hierarchies from the same source. A
separate convention records the program, on the root only: [spec/provenance.md](../../spec/provenance.md),
whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else; that layout is what a producer of the format
writes. A reader ignores the members it does not know, and the convention's JSON Schema accepts them
without checking them.

**The source metadata node.** The keys of a file read as a store's empty files
([§13](#13-the-sources-bytes)) are on the group `refkv_source`, a child of the root, which declares
the convention with them as its source metadata. This convention keeps no other source metadata and
no arrays on it. Producers SHOULD store its documents so that a reader fetches them only when it
opens the node (refkv writes them with the chunks, not with the documents read when an archive is
opened). The node's `zarr.json` exists only when it has source metadata. The references to the
source's bytes are under it too, as keys that are not nodes ([§13](#13-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where the convention places them:

| member | defined by | on |
|---|---|---|
| `_LINKS`, `_DTYPE`, `_REFERENCE_FIELDS` | hdmf-zarr's Zarr v3 convention, the target format ([§2](#2-the-hierarchy)) | the groups, arrays of object references and arrays of records with reference members [§2.1](#21-declaration-and-attributes) gives them to |
| `zarr_conventions` | [`Declaration`](#type-declaration) | the nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata. This convention departs from this: a
node's attributes are also the source's own HDF5 attributes, beside the key
([§2.1](#21-declaration-and-attributes)).

## 10. Arrays

Every dataset's array's `zarr.json` is the JSON object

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

with no other members but that `dimension_names` may be absent, and the values [§3](#3-datasets)
gives, with the dataset's own chunks and filters. Chunk keys are `<array path>/c/<i0>/<i1>/...`
(`<array path>/c` for an array of rank 0). A chunk whose data the file does not contain has no entry
(it reads as the fill value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis ([§3](#3-datasets)) |
| `data_type` | string or object | required | a Zarr v3 data type, by the dataset's datatype ([§3.1](#31-data-types), [§3.3](#33-compounds)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis ([§3.2](#32-chunks)) |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number, string, boolean or object | required | the dataset's fill value, or the data type's zero ([§3](#3-datasets)), not always `0` |
| `codecs` | array of object | required | the codecs below |
| `dimension_names` | array of string or null | optional | the axes' names, in order ([§3](#3-datasets)); absent when every axis's name is `null` |
| `attributes` | object | required | the members of [§2.1](#21-declaration-and-attributes): the dataset's HDF5 attributes, `_DTYPE`, `_REFERENCE_FIELDS`, and a [`Declaration`](#type-declaration) with the dataset's source metadata ([§9](#9-attributes)) |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | an HDF5 group's: the members of [§2.1](#21-declaration-and-attributes), its HDF5 attributes, `_LINKS`, and a [`Declaration`](#type-declaration) when the group declares the convention ([§9](#9-attributes)); `refkv_source`'s: a `Declaration` |

**Codecs.** `codecs` is the codecs [§3.1](#31-data-types) gives a datatype before the filters, then,
for a chunked dataset, its filters' codecs, in pipeline order ([§3.1](#31-data-types), **Filters**).

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own (and its names for numcodecs' codecs), imagecodecs-zarr's, or refkv's own,
which are named `refkv.<codec>`:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `blosc` | zarr-python | zarr-python |  |
| `bytes` | zarr-python | zarr-python |  |
| `imagecodecs_lz4h5` | imagecodecs-zarr | imagecodecs-zarr |  |
| `imagecodecs_lzf` | imagecodecs-zarr | imagecodecs-zarr |  |
| `numcodecs.shuffle` | zarr-python | zarr-python |  |
| `numcodecs.zlib` | zarr-python | zarr-python |  |
| `refkv.h5_bitshuffle` | refkv | refkv | [§3.4](#34-the-codec-refkvh5_bitshuffle) |
| `vlen-utf8` | zarr-python | zarr-python |  |
| `zstd` | zarr-python | zarr-python |  |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says: `imagecodecs_bitshuffle` handles neither the bitshuffle filter's blocks' framing nor LZ4
([§3.4](#34-the-codec-refkvh5_bitshuffle)). refkv's Python package provides its own codecs to
zarr-python through the `zarr.codecs` entry points, and the `images` extra installs
imagecodecs-zarr.

## 11. Source metadata as JSON

[§7](#7-source-metadata) lists, for each node, the file's fields and how each becomes a member of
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
  | a floating-point number | <a id="type-float"></a>`Float` | a number, the source's value converted to binary64 exactly (a binary32 value included); NaN, +∞ and −∞ are the strings `"NaN"`, `"Infinity"` and `"-Infinity"`, as Zarr fill values are. −0 may be written as `0` or `-0.0`; the two are equal |
  | a text field | <a id="type-text"></a>`Text` | a **text value**: a string, or the object `{"latin1": T}` (below) |
  | a name taken from the source (a link's or an attribute's name) | <a id="type-name"></a>`Name` | a string, read as a text value is but without the tag: UTF-8 if valid, else ISO 8859-1 |
  | an array of values | `array of T` | an array, in order |
  | opaque bytes (binary fields and payloads the convention does not decode) | <a id="type-base64"></a>`Base64` | the string of their base64 encoding (RFC 4648 §4, with padding) |

- **Text values.** A fixed-size character field's text is its bytes up to the first NUL (all of
  them if there is none). If the bytes are valid UTF-8, the text value is the JSON string they
  encode. Otherwise it is the object `{"latin1": T}`, where `T` is the string in which each byte
  `b` is the code point U+00`bb` (ISO 8859-1, not windows-1252, which some decoders give for that
  label). The tag keeps two byte strings that would read alike apart (`C3 A9` is `"é"`, `E9` is
  `{"latin1": "é"}`), so the bytes can always be recovered.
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

## 12. Source values as arrays

This convention keeps none of the source's values as arrays of the source metadata node. A
contiguous dataset's data ([§3.2](#32-chunks)), and the elements of a dataset of variable-length
strings ([§4](#4-variable-length-strings)), object references ([§5](#5-object-references)) or
records ([§3.3](#33-compounds)), are cut as **contiguous values**, by the rule below, with the
element and the chunk limit those sections give. A contiguous dataset's chunks are the bytes below;
the others' are the bytes their sections give.

<a id="type-contiguous"></a>**Contiguous values** (an array of shape `S`, of rank `r`, whose elements of `e` bytes the source
holds contiguously in row-major order, as rows of numbers or of fixed-size records) are cut so that
no chunk holds more than the chunk limit and none lies outside the array. With
`s_j = e × S[j+1] × … × S[r−1]`, the bytes of one index along axis `j`, and `L` the chunk limit, an
axis `j` with `s_j ≤ L` and `n = S[j]` is cut into `k = ceil(n / floor(L / s_j))` chunks, or rather,
among the counts `q = k`, …, `min(2k, n)` (each with chunks of `c = ceil(n / q)` indices and the
edge padding `(ceil(n / c) × c − n) × s_j` bytes), the first whose padding is at most 1024 bytes,
or, if none is, the one with the least padding (the first of equals), when that padding is at most
64512 bytes (2^16 − 2^10) and, times the number of edge chunks (`S[0] × … × S[j−1]`), at most 2^20
bytes or 1/64 of the array's bytes (`floor(e × S[0] × … × S[r−1] / 64)`), whichever is larger. The
cut axis `a` is the first `j` with `s_j ≤ L` (`e` is at most `L`) that some such count fits, or the
last axis, with `k` chunks, if none does. The chunk shape is 1 along the axes before `a`, `c` along
`a` and `S[j]` along those after, and the grid has `ceil(n / c)` chunks along `a`. The chunk at
`(i_0, …, i_{a−1}, q, 0, …, 0)` is the `m × s_a` bytes, `m = min(c, n − q × c)`, that start
`((… (i_0 × S[1] + i_1) × … ) × S[a−1] + i_{a−1}) × n × s_a + q × c × s_a` bytes into the values;
when `m < c` it is padded with `(c − m) × s_a` zero bytes, a literal of the reference when the
reference fits in a payload ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and otherwise the
chunk is copied with its padding. (A profile may name that literal's bytes as a range of its zero
data source instead, as [spec/zarrify.md §1.2](../../spec/zarrify.md#12-input) allows: the chunk is copied
all the same when the reference, with the literal, would not fit.) An array of rank 0 is one chunk;
an array with a size of 0 has no chunks, and the chunk shape `max(1, S[j])`.

What each chunk holds is these bytes. A producer references them in the source where it can, and
copies them where it must.

## 13. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by the format's own
specification. Which entries hold them depends on the input
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§1.8](../../spec/zarrify.md#18-files-read-as-stores)):

- **A file.** The entry `refkv_source/file` is a reference whose single range is `(0, 0, Z)`, the
  whole file, `Z` its size, and the root's [`Source`](#type-source) has the member `size`, `Z`.
  There is no such entry when `Z` is 0.
- **A file read as a store** ([§8.6](#86-external-files)), whose objects are then the files it
  found, the named one and those the profile probed for, read or not. Every object whose size `s`
  is not 0, and that no other entry of the hierarchy references whole (by a range of that object
  from 0, of `s` bytes, as a chunk object's entry does), is the entry `refkv_source/objects/<k>`,
  `k` its key escaped (below), a reference whose single range is the whole object. The keys of the
  objects of size 0 are the member `empty` of `refkv_source`'s source metadata
  ([§9](#9-attributes)), in ascending order of their UTF-8 bytes, present only when it is not
  empty. So every object of the store is referenced whole, in one range, by an entry, or named in
  `empty`.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node ([§9](#9-attributes)), present when it has source metadata: its `empty` member, when present |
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
a file re-published under one name, a file beside it replaced. The source table pins each of these
references' sources ([spec/refkv.md §5.1](../../spec/refkv.md#51-pins)): a file input's with its size, and
its strong ETag when every response gave the same one ([spec/zarrify.md
§1.2](../../spec/zarrify.md#12-input)); a file read as a store's objects with their sizes alone
([spec/zarrify.md §1.8](../../spec/zarrify.md#18-files-read-as-stores)). A reader that reads any range of a
pinned source, a chunk's or this entry's, fails rather than return the bytes of a source whose pin
no longer holds; but a size pin does not tell apart two objects of one size. **An object pinned by
its size alone and replaced by another of the same size is detected only in an archive made with
checksums** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), **Checksums**), which carries the
CRC-32C of each referenced range, `refkv_source/file`'s and each `refkv_source/objects/<k>`'s among
them: reading that entry whole checks the whole file, or object, against the bytes the archive was
made from, which a size pin does not, and which no ETag gives for a local file or for a server that
sends none. refkv's `refkv.build.read_source`, which re-parses a file input for what the convention
does not present, compares the file's size with the one the root records. To detect such a
replacement, make the archive with checksums.

These entries are references, not nodes. A node of the presented hierarchy at `refkv_source` or
below it would reject the input; this convention presents none there, since a root link named
`refkv_source` is not presented (reason `reserved`, [§2.2](#22-paths)).
