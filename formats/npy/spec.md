# NumPy

The Zarr layout of a NumPy file: a `.npy` file, which holds one array, or a `.npz`
archive, a ZIP file of `.npy` members such as `np.savez` and `np.savez_compressed` write. The rules this convention
shares with refkv's other conventions are stated in
[Part 3](#part-3-the-conventions-general-rules), for it alone. How refkv produces this layout as a reference store, and which files it
accepts, is the NumPy profile, [Part 2](#part-2-the-profile) below.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `62b1d1ba-8eb3-465c-a333-75e096fce519` ·
Schema: [schema.json](schema.json)

Changes: [changes/npy/](changes/), one file per change.

Added 2026-10-30.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

Like MP3 and HDF5, NumPy's arrays are not images: the hierarchy holds each array as a plain
Zarr array, with no OME-NGFF metadata. The values stay in the file; each chunk is a range of
it, or, for a member that `np.savez_compressed` deflated, the member's deflate stream as a gzip
member.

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

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), its attributes a [`Declaration`](#type-declaration) and nothing else | the root ([§4](#4-the-hierarchy)): no `ome` member, since the hierarchy is not an image |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"npy"`, `version` the convention's version, `source.url` the file's URL and `source.size` its size |
| `zarr.json#/attributes/refkv_zarrified/npy` | attribute | [`NpyRoot`](#type-npyroot) | the root's source metadata ([§5.1](#51-the-root)) |
| `<name>/zarr.json` | array | [`NpyArray`](#type-npyarray) | an array ([§4.3](#43-the-arrays)): `array` for a `.npy` file, each presented member for a `.npz` archive ([§4.2](#42-an-npz-archive)) |
| `<name>/c/<coords>`, `<name>/c` | chunk | [`NpyChunk`](#type-npychunk) | every chunk of the array ([§8.4](#84-chunks)); `<name>/c` for an array of rank 0 |
| `refkv_source/file` | object | the reference `(0, 0, Z)`, `Z` the file's size | [the source's entries](#table-source): the file's bytes, whole ([§5](#5-source-metadata)) |

| placeholder | value |
|---|---|
| `<name>` | `array` for a `.npy` file; a presented member's name without `.npy` for a `.npz` archive ([§4.2](#42-an-npz-archive)) |
| `<coords>` | the chunk's coordinates along the array's axes, in decimal, one key segment each, in the axes' order ([§4.3](#43-the-arrays)) |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source
metadata of [§5.1](#51-the-root) as the member `"npy"`. Its CMO is:

```json
{
  "uuid": "62b1d1ba-8eb3-465c-a333-75e096fce519",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/npy/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/npy/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a NumPy source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables) says how to read
this and the other type tables), with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"62b1d1ba-8eb3-465c-a333-75e096fce519"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/npy/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-npy-v<N>/formats/npy/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/npy/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-npy-v<N>/formats/npy/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a NumPy source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, its tags and the URLs at each, and what a reader does with a version it
does not know, are those of [spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and
versions**.

The root's attributes are `zarr_conventions` and `refkv_zarrified` and nothing else: there is
no `ome` member, since the hierarchy is not an image. The arrays have no attributes.

## 2. The NPY format

A `.npy` file, and each `.npy` member of a `.npz` archive, is the NPY format of NumPy's
NEP 1 ("A simple file format for NumPy arrays"), in one of its versions 1.0, 2.0 and 3.0. It
is a **preamble**, then a **header**, then the **data**. All integers are little-endian.

| bytes | field | type | value |
|---|---|---|---|
| 0–5 | `magic` | `bytes[6]` | `93 4E 55 4D 50 59` (`\x93NUMPY`) |
| 6 | `major` | `u8` | the version's major number: 1, 2 or 3 |
| 7 | `minor` | `u8` | its minor number: 0 |
| 8–9, or 8–11 | `header_length` | `u16` (version 1), `u32` (versions 2 and 3) | `n`, the header's length in bytes |

The preamble is `p` bytes: 10 for version 1, 12 for versions 2 and 3. The **header** is the
`n` bytes after it: text, in ISO 8859-1 for versions 1 and 2 and in UTF-8 for version 3,
holding a Python dictionary literal. NumPy writes it as `repr` writes a dictionary of three
members, `descr`, `fortran_order` and `shape`, followed by spaces and a newline that pad the
preamble and header to a multiple of 64 bytes (16 in older versions of NumPy):

```
{'descr': '<f8', 'fortran_order': False, 'shape': (3, 4), }
```

The data is the `B` bytes after the header, at offset `p + n`: the array's elements, each of
`e` bytes, in C order (the last index varying fastest) when `fortran_order` is false, and in
Fortran order (the first index varying fastest) when it is true. `B` is `e` times the
product of `shape` (1 for the shape `()`, an array of rank 0).

**The literal.** The header's text is read as this subset of Python's literals, the one NumPy
writes:

```
header  = ws "{" ws [entry {ws "," ws entry} [ws ","]] ws "}" ws
entry   = string ws ":" ws value
value   = string | integer | "True" | "False" | tuple | list
tuple   = "(" ws ")" | "(" ws value ws "," ws ")" | "(" ws value {ws "," ws value} [ws ","] ws ")"
list    = "[" ws [value {ws "," ws value} [ws ","]] ws "]"
integer = digit {digit} ["L"]
string  = "'" {char} "'" | '"' {char} '"'
ws      = {" " | "\t" | "\n" | "\r"}
```

An integer's `L` is a Python 2 long, as files that Python 2 wrote have them (`(2L,)`); the
integer is its digits. A `char` is any character but the quote that opens the string, a
backslash and a line break, or an escape: `\\`, `\'`, `\"`, `\n`, `\r`, `\t`, `\xHH`,
`\uHHHH` and `\UHHHHHHHH` (`H` a hexadecimal digit), the character they name. A tuple of one value needs its comma, as in
Python: `(3,)`.

**The members.** The dictionary has exactly the members `descr`, `fortran_order` and
`shape`, each once, in any order:

- `fortran_order` is `True` or `False`;
- `shape` is a tuple of integers, the array's size along each of its axes, each from 0 to
  2^64 − 1, at most 64 of them (NumPy's limit);
- `descr` is a **type string** ([§3](#3-data-types)), or a list of **fields**, a structured
  data type: each field a tuple `(name, descr)`, `name` a string and `descr` a type string or
  a list of fields.

## 3. Data types

A type string is a byte order, then a kind, then a size: `<` little-endian, `>` big-endian,
`|` not applicable. The Zarr data type, the element's size `e` and the codec's byte order:

| type string | Zarr data type | `e` | byte order |
|---|---|---|---|
| `|b1` | `bool` | 1 | none |
| `|i1`, `|u1` (`<` or `>` also) | `int8`, `uint8` | 1 | none |
| `Ei2`, `Ei4`, `Ei8`, `Eu2`, `Eu4`, `Eu8` | `int16` … `int64`, `uint16` … `uint64` | 2, 4, 8 | `E` |
| `Ef2`, `Ef4`, `Ef8` | `float16`, `float32`, `float64` | 2, 4, 8 | `E` |
| `Ec8`, `Ec16` | `complex64`, `complex128` | 8, 16 | `E` |
| `EM8[U]`, `EM8[kU]` | `{"name": "numpy.datetime64", "configuration": {"unit": U, "scale_factor": k}}` | 8 | `E` |
| `Em8[U]`, `Em8[kU]` | `{"name": "numpy.timedelta64", "configuration": {"unit": U, "scale_factor": k}}` | 8 | `E` |
| `EU<n>`, `n ≥ 1` | `{"name": "fixed_length_utf32", "configuration": {"length_bytes": 4n}}` | `4n` | `E` |
| `|S<n>`, `|V<n>`, `n ≥ 1` (`<` or `>` also; `a<n>`, an old name of `S<n>`, also) | `uint8`, with a trailing axis of `n` ([§4.3](#43-the-arrays)) | `n` | none |
| a list of fields | `{"name": "struct", "configuration": {"fields": F}}` | the fields' sizes, summed | the fields' (below) |

`E` is `<` or `>`. A datetime's or timedelta's unit `U` is one of `Y`, `M`, `W`, `D`, `h`,
`m`, `s`, `ms`, `us`, `ns`, `ps`, `fs` and `as`, and `k`, a positive integer, is 1 when it is
not written. A structured data type's `F` is its fields in order, each
`{"name": name, "data_type": D}`, `D` the field's Zarr data type: a field's type string is one
of the table's rows above `EU<n>` (numbers, booleans, datetimes and timedeltas), or a list of
fields of its own, a nested structure. A structure is presented only when its names are
unique and not empty, and its fields of more than one byte all have one byte order, the
codec's (none when every field is one byte).

Any other type string or list is **not presented**: an object array (`|O`, whose data is a
pickle), `f16` and `c32` (long doubles, which Zarr has no type for), a datetime or timedelta
without a unit, a size of 0, a type string with `=`, and a structure with a field of shape
(`(name, descr, shape)`), a padding field (an empty name), a string, bytes or void field, or two
byte orders. ([§7](#7-what-the-layout-does-not-express) lists what the layout does not
express.)

The fill value is the data type's zero: `false` for `bool`, `0` for a number (a float's
too), `[0, 0]` for a complex type, `0` for a datetime or timedelta, `""` for
`fixed_length_utf32`, and for a structure the object of its fields' fill values, by name. No
chunk of an array is missing, but those of an array of size 0.

## 4. The hierarchy

The hierarchy is a group at the root: the root `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": A}`, where `A` has `zarr_conventions`
and `refkv_zarrified` ([§1](#1-declaration)) and nothing else.

### 4.1 An NPY file

A `.npy` file's array is the root's one child, at path `array`
([§4.3](#43-the-arrays)).

### 4.2 An NPZ archive

A `.npz` archive is a ZIP file ([§8.3](#83-the-archive)) whose **members** are its central
directory's entries, in its order. A member is **presented**, as an array at the path `K`,
its **name**, when:

- its file name ends with `.npy`, and `K` is the file name without it;
- `K` is a Zarr node name: it is not empty, has no `/`, is not `.` or `..`, does not start
  with `__`, and is not `zarr.json`; and it is not `refkv_source`;
- it is stored (method 0) or deflated (method 8), its preamble and header are those of
  [§2](#2-the-npy-format), its data type is one of [§3](#3-data-types)'s, and its data lies
  within its stored bytes; a deflated member's preamble, header and data are its **stream**,
  the bytes its deflate data inflates to, and its data ends the stream.

A presented member's array is what `np.load` gives for the key `K`: NumPy's `NpzFile` names
its arrays so. Every other member is **not presented**, with a reason
([§5.1](#51-the-root)): it is in the root's source metadata, and its bytes are in the file's.

### 4.3 The arrays

An array's **stored shape** is `shape` reversed when `fortran_order` is true and the rank `r`
is at least 2, and `shape` otherwise: the shape whose C order is the data's order. A data
type with a trailing axis (`|S<n>` and `|V<n>`) adds `n` to the end of both: an element's
bytes are its last, fastest axis whatever the order.

<a id="type-npyarray"></a>**`NpyArray`**, an array's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | `shape`, then `n` for a trailing axis |
| `data_type` | string or object | required | the Zarr data type of [§3](#3-data-types) |
| `chunk_grid` | object | required | regular; its chunk shape is the cut of the stored shape ([§8.4](#84-chunks)), reversed back (but for the trailing axis) when the stored shape is reversed; a deflated member's is its `shape` (each size at least 1): one chunk |
| `fill_value` | as the data type | required | the data type's zero ([§3](#3-data-types)) |
| `codecs` | array of object | required | `[{"name": "transpose", "configuration": {"order": O}}]` when the stored shape is reversed, `O` = `[r − 1, …, 1, 0]` (then `r` for a trailing axis); then `{"name": "bytes", "configuration": {"endian": E}}`, `E` the data type's byte order, `"little"` or `"big"`, or `{"name": "bytes"}` when it has none; then, for a deflated member, `{"name": "refkv.skip", "configuration": {"length": p + n}}` and `{"name": "gzip", "configuration": {"level": 6}}` ([§4.4](#44-the-refkvskip-codec)) |
| `dimension_names` | array of string | required | `dim_0`, `dim_1`, … `dim_{r−1}`, then `byte` for a trailing axis (xarray's names for a NumPy array's axes) |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

A value of the array at index `i` is the element at index `i` of the NPY data, as NumPy reads
it; a value of a trailing axis is a byte of its element.

### 4.4 The `refkv.skip` codec

<a id="codec-refkv-skip"></a>`refkv.skip` is a bytes-to-bytes codec, configuration
`{"length": k}`, or `{"length": k, "keep": n}`, `k` and `n` non-negative integers. Decoding drops the first `k` bytes of its input,
which MUST have at least `k`, and, with `keep`, any after the `n` that follow them, which it
MUST have too; encoding puts `k` zero bytes before its input. (A compressed FITS file's arrays use
`keep`, [fits §2.1](../fits/spec.md#21-a-compressed-file): what its stream decodes to goes on past the array.) A deflated
member's chunk is its stream as a gzip member ([§8.4](#84-chunks)): `gzip` decodes it to the
stream, the NPY preamble and header and then the data, and `refkv.skip`, with `k` the `p + n`
bytes of the preamble and header, leaves the data, which `bytes` decodes. (No codec of
zarr-python, numcodecs or imagecodecs drops a prefix of more than a checksum's 4 bytes.)

## 5. Source metadata

The root's source metadata `S` ([§9](#9-attributes)) is an
[`NpyRoot`](#type-npyroot), translated by
[§11](#11-source-metadata-as-json). Everything the file holds is
in its bytes, which the hierarchy references at `refkv_source/file`
([§13](#13-the-sources-bytes)).

### 5.1 The root

<a id="type-npyroot"></a>**`NpyRoot`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `kind` | string | required | `"npy"` or `"npz"` |
| `array` | [`NpyHeader`](#type-npyheader) | a `.npy` file's | its array's header |
| `members` | array of [`NpyMember`](#type-npymember) | a `.npz` archive's | its members, in central directory order |

<a id="type-npyheader"></a>**`NpyHeader`**, an NPY preamble and header:

| member | type | presence | value |
|---|---|---|---|
| `version` | array of integer | required | `[major, minor]` |
| `descr` | string or array | required | the header's `descr`: a type string as it is, or an array of fields, each `[name, descr]` (`[name, descr, shape]` for a field of shape, its shape an array of integers); a field's `descr` may be a sub-array type, `[descr, shape]`, in a member's header that [§4.2](#42-an-npz-archive) does not present (`datatype`) |
| `fortran_order` | boolean | required | the header's `fortran_order` |
| `shape` | array of integer | required | the header's `shape` |
| `offset` | integer | required | the data's offset in the file; a deflated member's, in its stream (`p + n`) |

<a id="type-npymember"></a>**`NpyMember`**, a member of a `.npz` archive:

| member | type | presence | value |
|---|---|---|---|
| `name` | [`Text`](#type-text) | required | its file name |
| `method` | integer | required | its compression method (0 stored, 8 deflated) |
| `size` | integer | required | its size, uncompressed |
| `compressed_size` | integer | required | its size as stored |
| `path` | string | when presented | `K`, its array's path |
| `reason` | string | when not presented | why ([§4.2](#42-an-npz-archive)): `not_npy` (its file name does not end with `.npy`), `name` (`K` is not a node name), `reserved` (`K` is `refkv_source`), `method` (it is neither stored nor deflated), `header` (its preamble or header is not [§2](#2-the-npy-format)'s, or its deflate data ends or is invalid before its header does), `datatype` (its data type is not [§3](#3-data-types)'s), `size` (its data does not lie within its stored bytes, or does not end its stream) |
| `header` | [`NpyHeader`](#type-npyheader) | when it was read | its header: a stored or deflated `.npy` member whose header is [§2](#2-the-npy-format)'s, presented or not, but for a `reserved` or `name` one, which has none |

## 6. Example

A `.npy` file at `https://example.org/a.npy` (the fixture `formats/npy/fixtures/npy_c_float64.npy`)
holds a `3 × 4` float64 array, little-endian, in C order: a 128-byte preamble and header,
then 96 bytes of data. Its root `zarr.json` has these attributes:

```json
{
  "zarr_conventions": [{
    "uuid": "62b1d1ba-8eb3-465c-a333-75e096fce519",
    "schema_url": "https://d-v-b.github.io/refkv/conventions/npy/schema.json",
    "spec_url": "https://d-v-b.github.io/refkv/conventions/npy/",
    "name": "refkv_zarrified",
    "description": "The Zarr layout of a NumPy source zarrified by refkv, and the source's metadata"
  }],
  "refkv_zarrified": {
    "profile": "npy",
    "version": 0,
    "source": {"url": "https://example.org/a.npy", "size": 224},
    "npy": {
      "kind": "npy",
      "array": {"version": [1, 0], "descr": "<f8", "fortran_order": false, "shape": [3, 4], "offset": 128}
    }
  }
}
```

Its array, `array/zarr.json`:

```json
{
  "zarr_format": 3,
  "node_type": "array",
  "shape": [3, 4],
  "data_type": "float64",
  "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [3, 4]}},
  "chunk_key_encoding": {"name": "default", "configuration": {"separator": "/"}},
  "fill_value": 0,
  "codecs": [{"name": "bytes", "configuration": {"endian": "little"}}],
  "dimension_names": ["dim_0", "dim_1"],
  "attributes": {}
}
```

Its one chunk, `array/c/0/0`, is the range `(128, 96)` of source 0. Written in Fortran order
(`npy_f_float64.npy`), the same array has the codecs
`[{"name": "transpose", "configuration": {"order": [1, 0]}}, {"name": "bytes", ...}]`: its
chunk's bytes are the array's transpose in C order, which is the file's order.

A `.npz` archive of `np.savez(f, image=a, labels=b)` has the arrays `image` and `labels`.
`np.savez_compressed` deflates its members: then each array is one chunk, the member's deflate
data between a gzip header and trailer, and its codecs end with `refkv.skip` and `gzip`
([§4.4](#44-the-refkvskip-codec)). The member `fortran.npy` of `formats/npy/fixtures/npz_compressed.npz`,
a `3 × 4 × 5` big-endian `uint16` array in Fortran order, has the codecs

```json
[
  {"name": "transpose", "configuration": {"order": [2, 1, 0]}},
  {"name": "bytes", "configuration": {"endian": "big"}},
  {"name": "refkv.skip", "configuration": {"length": 128}},
  {"name": "gzip", "configuration": {"level": 6}}
]
```

and its one chunk, `fortran/c/0/0/0`, is the literal `1F 8B 08 00 00 00 00 00 00 FF`, the
member's 189 bytes of deflate data, and the member's CRC-32 and size (248) as two `u32`s.

## 7. What the layout does not express

This section is informative.

- **Compressed archives.** `np.savez_compressed` deflates each member, its NPY header and its
  data together, so no range of the file holds the array's elements: a deflate stream can only
  be read from its start. Such a member is one chunk, however large, and reading any of its
  elements inflates all of it: a 1 GiB member is a 1 GiB chunk, which a reader holds in memory
  whole, and fetches whole over HTTP. A viewer that reads an array in tiles (Neuroglancer)
  reads it at most once at a time, but cannot show a part of it sooner. Members compressed
  with another method (bzip2, LZMA) are not presented (`method`).
- **Object arrays** hold Python objects as a pickle, which is code, not data: an object array
  is not presented, and `np.load` reads one only with `allow_pickle=True`.
- **Long doubles** (`f16`, `c32`, and `f12` on some platforms) have no Zarr data type.
- **Structures** with padding, fields of shape, or string fields have no `struct` of the
  zarr-extensions that holds them field for field; the record's bytes are in the file's.
- **Fixed-length bytes and voids** (`|S<n>`, `|V<n>`) are `uint8` with a trailing axis, as the
  HDF5 convention's fixed-length strings are ([hdf5.md §3.1](../hdf5/spec.md#31-data-types)): a reader
  that wants NumPy's `S<n>` views the last axis as one element.
- **Field titles and the header's other text.** The header's spacing, its member order, and
  anything a later NumPy writes beyond the three members are in the file's bytes, not in
  the layout.

# Part 2. The profile

The NumPy profile of [spec/zarrify.md](../../spec/zarrify.md) is [§8](#8-numpy-profile) of this
document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 8. NumPy profile

### 8.1 Signature

The input is a `.npy` file or a `.npz` archive, which its **signature**
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/npy/profile.json](../../formats/npy/profile.json), before the SAFE profile's) chose: bytes 0–5 of `H` are
`93 4E 55 4D 50 59` (a `.npy` file); or bytes 0–3 are `50 4B 03 04`, a ZIP local file header,
whose file name (its length the `u16` at byte 26, the name at byte 30, within `H`) ends with
`.npy` (a `.npz` archive). A ZIP file whose first member is not a `.npy` member does not
match.

### 8.2 An NPY file

The preamble is the file's first bytes, and the header the `n` after it
([the convention §2](#2-the-npy-format)). The input is rejected unless all of these hold,
checked in this order:

- **Preamble:** the file has at least 10 bytes, and `major` is 1, 2 or 3 and `minor` 0, and,
  for versions 2 and 3, at least 12 bytes.
- **Header:** `p + n` is at most the file's size.
- **Text:** a version 3 header is UTF-8.
- **Literal:** the header is a literal of [the convention §2](#2-the-npy-format), a
  dictionary of exactly the members `descr`, `fortran_order` and `shape`, each of its type.
- **Data type:** `descr` is presented ([the convention §3](#3-data-types)).
- **Data size:** `B` computed exactly is at most 2^53 − 1, and `p + n + B` is at most the
  file's size.

Bytes after the data are allowed (a gap).

### 8.3 The archive

The archive is read as [safe.md §8.4](../safe/spec.md#84-the-zip-form) reads the zip form, for its
**end of central directory**, its **central directory** and its **local headers**, with the
same checks: the end records, ZIP64, the central directory's entries (disk 0, not encrypted,
a UTF-8 name), each local header's signature, and the members' ranges `[lho, ds + cs)` lying
before the central directory and not overlapping. Every member's local header is read,
whatever its size. Besides:

- **Names:** no two members have the same file name.
- **No product:** the members are not a SAFE product: none of [safe.md §8.4](../safe/spec.md#84-the-zip-form)'s rules on names,
  directories and methods apply.
- **Stored members:** a stored member (method 0) MUST have `cs = us`.
- **Members:** a stored or deflated member whose file name ends with `.npy` has its preamble
  and header read from its data, at `ds` (a deflated member's from its stream, which is
  inflated as far as its header ends), by
  [§8.2](#82-an-npy-file)'s checks, each of which makes the member not presented
  ([the convention §4.2](#42-an-npz-archive)) instead of rejecting the input: the preamble and
  header (`header`), the data type (`datatype`), and the data size, `p + n + B` at most `cs`
  (`size`); a deflated member's deflate data that ends, or is invalid, before its header does
  (`header`); and a deflated member's data
  that does not end its stream, `p + n + B = us` (`size`). A member that is neither stored nor deflated is not read (`method`).
  A deflated member's stream is inflated to read its header within the budget
  `npy.max_inflated_header`, 2^20 bytes, a limit a caller raises
  ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): it is inflated at most that far,
  and a stream that inflates that far with a header that ends past it, `p + n > 2^20`, refuses
  the input (one whose deflate data ends or is invalid first is the reason `header`), `budget: a deflated member's NPY header ends at byte <p + n>
  of its stream, past <limit> (limit "npy.max_inflated_header")`.
- **Arrays:** at least one member is presented; otherwise the input is rejected, with each
  member's reason: `no member can be presented: a.npy (method), b.txt (not_npy)`. The parser
  checks this without the reasons `name` and `reserved`, which are an output's (of this
  convention, [§8.6](#86-the-description)), and refkv's convention checks it with those reasons,
  before the run is done. So where the parser rejects the input, a member the output gives `name`
  or `reserved` is listed with the reason the parser found for it.

### 8.4 Chunks

A stored array's data is `B` contiguous bytes at offset `v`, its elements in the order of its
stored shape ([the convention §4.3](#43-the-arrays)), C order. Every chunk of the array is
present. The data is cut as [the convention §12](#12-source-values-as-arrays)
cuts contiguous values of the stored shape (the trailing axis included, with the element its
byte), with the **chunk limit 2^20 bytes** (1 MiB); the chunk shape along each axis is the
cut's, put in the array's axis order. An array of rank 0 is one chunk, `<name>/c`, the range
`(0, v, e)`; an array with a size of 0 has none.

<a id="type-npychunk"></a>**`NpyChunk`**, the chunk that starts `o` bytes into the data and
holds `l` of its bytes, padded with `p` zero bytes
([the convention §12](#12-source-values-as-arrays); `p` is 0 but for an edge chunk
along the cut axis):

| part | range | presence | value |
|---|---|---|---|
| the values | source range `(0, v + o, l)` | required | the chunk's bytes in the file |
| the padding | source range `(1, 0, p)` | optional | when `p > 0`: the first `p` bytes of the output's **zero data source** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), which holds as many zero bytes as the most padding any reference of the output holds |

Where [the convention §12](#12-source-values-as-arrays) copies the chunk (its
reference, with the padding as a literal range, would not fit in a payload), it is instead
`bytes`: the `l` bytes and the `p` zero bytes. The output's source table is source 0,
followed by the zero data source when a reference is padded.

A deflated member's array, of `B > 0` bytes, is one chunk, `<name>/c/0/…/0` (one `0` for each
of its axes, a trailing axis included; `<name>/c` for rank 0): its deflate data, the `cs`
bytes at `ds`, as a gzip member (RFC 1952), which inflates to its stream. Its reference is
never copied: its literals are 18 bytes. With `B = 0` it has none.

<a id="type-npydeflatedchunk"></a>**`NpyDeflatedChunk`**:

| part | range | presence | value |
|---|---|---|---|
| the gzip header | literal | required | `1F 8B 08 00 00 00 00 00 00 FF`: deflate, no flags, no time, no extra flags, an unknown operating system |
| the deflate data | source range `(0, ds, cs)` | required | the member's data in the file |
| the gzip trailer | literal | required | the member's CRC-32 (the central directory's), then `us` modulo 2^32, each a `u32` |

The archive has no other entries than the root's and the arrays' `zarr.json`, the arrays'
chunks, and the reference to the file's bytes ([the convention §13](#13-the-sources-bytes)).

### 8.5 Summary

This section is informative. Both implementations print a one-line JSON summary, with these
members:

| member | value |
|---|---|
| `kind` | `"npy"` or `"npz"` |
| `arrays` | each presented array's `{"path", "dataType", "shape", "order", "chunkShape", "chunks"}`, `order` `"C"` or `"F"`, in the archive's central directory order |
| `unpresented` | the members not presented, a count by reason (`{}` for a `.npy` file) |

### 8.6 The description

This section is not part of the convention: nothing it specifies is written in an output. A NumPy
parser returns, beside the IR, a **description** of the file: what it found of the source, for a
projection to read with the IR's stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). It holds none of an output's data
types, codecs or chunks. It is a JSON object with two members:

| member | value |
|---|---|
| `own` | the root's source metadata ([§5.1](#51-the-root)), but for the members an output leaves out (below) |
| `arrays` | the arrays the profile presents, and those an output leaves out (below), in the output's order: a `.npy` file's one, or a `.npz` archive's presented members in its central directory's order |

and an entry of `arrays` has these:

| member | value |
|---|---|
| `path` | the array's path ([§4](#4-the-hierarchy)) |
| `header` | its NPY header's text, decoded as its version says ([§2](#2-the-npy-format)): the array's declaration |
| `stored` | the id of the IR element that keys its stored array, its `header` element |
| `deflate` | a deflated member's only: `crc` and `size`, its central directory entry's CRC-32 and its uncompressed size (which a ZIP64 entry's 32-bit fields do not hold) |

The profile's projection reads an array's shape and its order from its stored array, its data
from the chunk map (one unit, its `data` element), and its data type, byte order and fill value
from `header`'s `descr` ([§3](#3-data-types)). A deflated member's `header` and `data` are in
the space of the derived element that is its stream
([formats/npy/source-model.md](source-model.md)): the stream is that
element's extent in the file, and the offset the `refkv.skip` codec skips to
([§8.4](#84-chunks)) is its `data` element's in that space (its header's end, for an array of
no elements). A stored array may have no grid, and so no unit, for an array the profile presents all
the same: one of a type NumPy's own layout gives no size, `a<n>`, which [§3](#3-data-types) reads
as `S<n>`. The projection then reads the declaring structure for the rest
([spec/stored-array.md §2.3](../../spec/stored-array.md#23-the-grid)): its data is the `data` element
beside its header.

The parser still decides which members are presented and at which path
([§8.3](#83-the-archive)), but for a member `refkv_source.npy`, and one whose `K` is not a Zarr node
name ([§4.2](#42-an-npz-archive)), which it reads as any other: where its array can be presented,
`own` gives its path and `arrays` has it. The profile's projection leaves that array out, and
gives the member the reason `reserved` (a member `refkv_source.npy`) or `name` (one whose `K` is
not a node name) and no header, whatever `own` says of it.
Another projection that declares this convention does the same. One that does not may put such an
array elsewhere. [source-model.md](source-model.md) and [stored-arrays.md](stored-arrays.md) call an
array presented when the parser's `arrays` has it, so those among them.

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
{"profile": "npy", "version": N, "source": {"url": "<U>", "size": Z}, "npy": S}
```

`N` is the convention's version, and `S` is the root's **source metadata**, an object whose
content [§5](#5-source-metadata) specifies: what the file's NPY headers, or the archive's central
directory, hold, translated by [§11](#11-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"npy"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"npy"` | [`NpyRoot`](#type-npyroot) | required | `S`, the root's source metadata, which always has at least one member |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the file |
| `size` | integer | required | `Z`, the file's size in bytes, after `url`: the input is a file ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§13](#13-the-sources-bytes)) |

There are no other members. The property holds no time and nothing about the program that
made the hierarchy, so that two conforming producers make equivalent
hierarchies from the same source. A separate convention records the program, on the root
only: [spec/provenance.md](../../spec/provenance.md), whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else ([§1](#1-declaration)); that layout is what
a producer of the convention writes. A reader ignores the members it does not know, and the
convention's JSON Schema accepts them without checking them.

**The source metadata node.** The convention has no metadata that grows with the data, and keeps
no source value as an array, so the group `refkv_source`, the source metadata node, has no
source metadata and no arrays, and no `zarr.json`. The reference to the source's bytes is under
it, as a key that is not a node ([§13](#13-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `zarr_conventions` | [`Declaration`](#type-declaration) | the root |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata.

## 10. Arrays

Every array's `zarr.json` is an [`NpyArray`](#type-npyarray) ([§4.3](#43-the-arrays)), an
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

with no other members. Chunk keys are `<array path>/c/<i0>/<i1>/...` (`<array path>/c` for an
array of rank 0). A chunk whose data the file does not contain has no entry (it reads as the fill
value): only an array of size 0 has none ([§3](#3-data-types)).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, which the convention gives ([§3](#3-data-types)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | the data type's zero ([§3](#3-data-types)) |
| `codecs` | array of object | required | the codecs [§4.3](#43-the-arrays) gives, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (`dim_0`, `dim_1`, …, then `byte` for a trailing axis, [§4.3](#43-the-arrays)) |
| `attributes` | object | required | `{}` |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | the members the convention gives: the root's, a [`Declaration`](#type-declaration) ([§9](#9-attributes)) |

`NpyArray` names the members it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape,
`fill_value`, `codecs`, `dimension_names` and `attributes`); the members it does not name are as
here.

**Codec names.** Every codec the convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own, or refkv's own, which are named `refkv.<codec>`. This table lists them,
one row per codec, by name:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |
| `gzip` | zarr-python | zarr-python |  |
| `refkv.skip` | refkv | refkv | [§4.4](#44-the-refkvskip-codec) |
| `transpose` | zarr-python | zarr-python |  |

refkv names a codec of its own only where none of the others decodes the chunks as the convention
says: no codec of the others drops the NPY header a deflated `.npz` member inflates to. refkv's
Python package provides its own codecs to zarr-python through the `zarr.codecs` entry points.

## 11. Source metadata as JSON

[§5](#5-source-metadata) lists the source's fields and how each becomes a member of `S`. Unless it
says otherwise:

- **Names.** A field's member is named as the NPY format and the ZIP format name the field, and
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

- **Text values.** If a text's bytes are valid UTF-8, the text value is the JSON string they
  encode. Otherwise it is the object `{"latin1": T}`, where `T` is the string in which each byte
  `b` is the code point U+00`bb` (ISO 8859-1, not windows-1252, which some decoders give for that
  label). The tag keeps two byte strings that would read alike apart (`C3 A9` is `"é"`, `E9` is
  `{"latin1": "é"}`), so the bytes can always be recovered.

Producers compare these as JSON values: numbers by their values (an integer exactly, every digit),
strings by their characters ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).

An `Integer` past 2^53 − 1 in magnitude has more digits than a binary64
value holds, so a consumer that needs its exact value parses integers as
big integers. In JavaScript, `JSON.parse` with a reviver that turns into a
`BigInt` only a number whose source text (`context.source`) matches
`^-?(0|[1-9][0-9]*)$` and that lies outside −(2^53 − 1) to 2^53 − 1 (any
other number, one with a fraction or an exponent among them, stays a
binary64); an engine whose `JSON.parse` gives a reviver no source text needs
a lossless JSON parser instead. Python's `json` module reads every integer
exactly. Where the convention reads an integer from decimal text (a header's `shape`), it reads it
within the range the NPY format declares for the value, or, where it declares none, within a range
the convention sets and says: an integer outside that range is no value of the format, and the
convention reads it as it reads text that is not a number. The NPY format declares none for a size
of `shape`, and the convention's is 0 to 2^64 − 1 ([§2](#2-the-npy-format)): a size of 2^64 or more,
like a size that is not an integer, rejects the input. An integer of the source's binary
fields is within its field's width.

These rules apply to values the convention translates from the source's bytes; it copies no JSON
document of the source.

## 12. Source values as arrays

This convention keeps no source value as an array of `refkv_source`, but a stored array's data is
cut as contiguous values are ([§8.4](#84-chunks)), of its stored shape, the trailing axis
included, with the chunk limit `L` = 2^20 bytes:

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

## 13. The source's bytes

The convention's hierarchy references the bytes it was made from, under `refkv_source`, and
records nothing of how a producer read them: no structure of the source beyond what the
convention presents. A reader that wants a value the hierarchy does not present reads it from
those bytes, by the NPY and ZIP formats. The input is a file
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): the entry `refkv_source/file` is a reference
whose single range is `(0, 0, Z)`, the whole file, `Z` its size, and the root's
[`Source`](#type-source) has the member `size`, `Z`. There is no such entry when `Z` is 0.

A `.npz` archive, an archive of entries, is a file: its bytes are `refkv_source/file`, and its
members are in the root's source metadata ([§5.1](#51-the-root)).

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/file` | object | the reference `(0, 0, Z)` | the file's bytes, whole; present when `Z` is not 0 |

No Zarr v3 or Zarr v2 reader opens a node at `refkv_source/file`.

**Checking the source** (informative). The source an archive references may change after it is made:
a file re-published under one name. The source table pins the file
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

These entries are references, not nodes. No node of the presented hierarchy is at `refkv_source`
or below it: a member whose name would be `refkv_source` is not presented, its reason `reserved`
([§4.2](#42-an-npz-archive)).
