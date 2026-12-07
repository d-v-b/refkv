# safetensors

The Zarr layout of a safetensors file: the named tensors of a machine learning model's weights,
as Hugging Face's `safetensors` library writes them (`model.safetensors`). The rules this
convention shares with refkv's other conventions are stated in
[Part 3](#part-3-the-conventions-general-rules), for it alone. How refkv produces this layout as a reference store, and which files it accepts, is the
safetensors profile, [Part 2](#part-2-the-profile) below. The format is the one the library's
README defines ([huggingface/safetensors](https://github.com/huggingface/safetensors#format)),
cited here as "the format"; where the README is silent, the library's reader
(`safetensors/src/tensor.rs`, version 0.7) decides.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `15e7ce39-d4ca-4514-8144-6e19d2a0341b` ·
Schema: [schema.json](schema.json)

Changes: [changes/safetensors/](changes/), one file per change.

Added 2026-11-01.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

Like NumPy's, a safetensors file's tensors are not images: the hierarchy holds each tensor as a
plain Zarr array, with no OME-NGFF metadata. The values stay in the file: each chunk is a range
of it.

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§14](#14-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is on the source metadata node ([§10](#10-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

## Layout

The hierarchy's entries ([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `zarr.json` | group | [`GroupDocument`](#type-groupdocument), its attributes a [`Declaration`](#type-declaration) and nothing else | the root ([§4](#4-the-hierarchy)) |
| `zarr.json#/attributes/zarr_conventions` | attribute | array of [`ConventionMetadata`](#type-conventionmetadata) | the CMO of [§1](#1-declaration) |
| `zarr.json#/attributes/refkv_zarrified` | attribute | [`RootProperty`](#type-rootproperty) | `profile` `"safetensors"`, `version` the convention's version, `source.url` the file's URL and `source.size` its size, or, for the store form ([§9](#9-the-store-form)), the store's URL alone |
| `zarr.json#/attributes/refkv_zarrified/safetensors` | attribute | [`SafetensorsRoot`](#type-safetensorsroot) | the root's source metadata ([§5.1](#51-the-root)) |
| `<group>/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes `{}` | a group that holds tensors whose names have a `/` ([§4.1](#41-paths)) |
| `<path>/zarr.json` | array | [`SafetensorsArray`](#type-safetensorsarray) | a presented tensor ([§4.2](#42-the-arrays)) |
| `<path>/c/<coords>`, `<path>/c` | chunk | [`SafetensorsChunk`](#type-safetensorschunk) | every chunk of the tensor ([§8.3](#83-chunks)); `<path>/c` for a tensor of rank 0 |
| `refkv_source/file` | object | [the reference `(0, 0, Z)`](#table-source) | the file's bytes, whole ([§14](#14-the-sources-bytes)); a file's only |
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the store form's ([§9.4](#94-chunks-and-sources)), when the store has an empty object or an ignored key: its source metadata `{"empty": E, "ignored": I}`, each member only when it is not empty |
| `refkv_source/objects/<k>` | object | [the reference `(i, 0, s)`](#table-source) | the store form's: each object that is not empty, whole, at its key `<k>` escaped ([§14](#14-the-sources-bytes)), every shard among them |

| placeholder | value |
|---|---|
| `<path>` | a presented tensor's path, its name ([§4.1](#41-paths)) |
| `<group>` | a proper prefix of a presented tensor's path that ends before one of its `/` |
| `<coords>` | the chunk's coordinates along the tensor's axes, in decimal, one key segment each |
| `<k>` | an object's key of the store form, its last segment escaped ([§14](#14-the-sources-bytes)); it stands for one or more segments |

## 1. Declaration

The root declares the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)), with its source
metadata of [§5.1](#51-the-root) as the member `"safetensors"`. Its CMO is:

```json
{
  "uuid": "15e7ce39-d4ca-4514-8144-6e19d2a0341b",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/safetensors/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/safetensors/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a safetensors source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables) says how to read
this and the other type tables), with no other members:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"15e7ce39-d4ca-4514-8144-6e19d2a0341b"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/safetensors/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-safetensors-v<N>/formats/safetensors/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/safetensors/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-safetensors-v<N>/formats/safetensors/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a safetensors source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

The convention's versions, its tags and the URLs at each, and what a reader does with a version it
does not know, are those of [spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and
versions**.

The root's attributes are `zarr_conventions` and `refkv_zarrified` and nothing else: there is
no `ome` member, since the hierarchy is not an image. The arrays and the other groups have no
attributes.

## 2. The safetensors format

A safetensors file is a **length**, then a **header**, then the **buffer**:

| bytes | field | type | value |
|---|---|---|---|
| 0–7 | `length` | `u64`, little-endian | `N`, the header's length in bytes |
| 8 to `8 + N − 1` | `header` | UTF-8 text | a JSON object, which starts with `{`; spaces (0x20) may pad it at its end |
| `8 + N` to the end | the buffer | bytes | the tensors' data, one after another, with no gap |

The library writes `N` as a multiple of 8, padding the header with spaces; real files that
other writers made have other lengths (the survey of [§7](#7-what-the-layout-does-not-express)
found `N` of 14283 and 10830).

The header's members are the **tensors**, each a tensor's **name** and its **entry**, and
optionally the member `__metadata__`, an object of string values (the file's free-form metadata,
often `{"format": "pt"}`). Their order is the writer's: the library writes `__metadata__` first
and the tensors by data type and name, so a tensor's place in the header is not its data's place
in the buffer. A tensor's entry is an object with these members:

| member | type | value |
|---|---|---|
| `dtype` | string | the tensor's **data type** ([§3](#3-data-types)) |
| `shape` | array of integer | the tensor's size along each of its axes, `[]` for a scalar (rank 0) |
| `data_offsets` | array of two integers | `[begin, end]`: its data is the bytes `[begin, end)` of the buffer, `8 + N + begin` to `8 + N + end` of the file |

An entry's other members, which the library ignores, are kept in the source metadata
([§5.1](#51-the-root)). A tensor's elements are in C order (the last index varying fastest), each
in little-endian byte order. Its data is `B = ⌈e · k / 8⌉` bytes, `e` the product of its shape
(1 for `[]`) and `k` its data type's bits; `e · k` is a multiple of 8. Sorted by `data_offsets`,
the tensors' data covers the buffer from its start to the end of the file, with no gap and no
overlap ([§8.2](#82-checks)).

## 3. Data types

A tensor's data type `dtype`, its bits `k`, and its Zarr data type and codecs
([§4.2](#42-the-arrays)):

| `dtype` | `k` | Zarr data type | from | `ml_dtypes` (Python) |
|---|---|---|---|---|
| `BOOL` | 8 | `bool` | Zarr v3 core | (NumPy's `bool`) |
| `U8`, `I8` | 8 | `uint8`, `int8` | core | |
| `U16`, `I16`, `U32`, `I32`, `U64`, `I64` | 16, 32, 64 | `uint16` … `int64` | core | |
| `F16`, `F32`, `F64` | 16, 32, 64 | `float16`, `float32`, `float64` | core | |
| `C64` | 64 | `complex64` | core | |
| `BF16` | 16 | `bfloat16` | [zarr-extensions](https://github.com/zarr-developers/zarr-extensions/tree/main/data-types/bfloat16) | `bfloat16` |
| `F8_E5M2` | 8 | `float8_e5m2` | [zarr-extensions](https://github.com/zarr-developers/zarr-extensions/tree/main/data-types/float8_e5m2) | `float8_e5m2` |
| `F8_E4M3` | 8 | [`refkv.float8_e4m3fn`](#31-the-refkvfloat8_e4m3fn-data-type) | this document | `float8_e4m3fn` |
| `F8_E4M3FNUZ` | 8 | `float8_e4m3fnuz` | [zarr-extensions](https://github.com/zarr-developers/zarr-extensions/tree/main/data-types/float8_e4m3fnuz) | `float8_e4m3fnuz` |
| `F8_E5M2FNUZ` | 8 | `float8_e5m2fnuz` | [zarr-extensions](https://github.com/zarr-developers/zarr-extensions/tree/main/data-types/float8_e5m2fnuz) | `float8_e5m2fnuz` |
| `F8_E8M0` | 8 | `float8_e8m0fnu` | [zarr-extensions](https://github.com/zarr-developers/zarr-extensions/tree/main/data-types/float8_e8m0fnu) | `float8_e8m0fnu` |
| `F4` | 4 | `float4_e2m1fn`, packed ([§3.2](#32-packed-data-types)) | [zarr-extensions](https://github.com/zarr-developers/zarr-extensions/tree/main/data-types/float4_e2m1fn) | `float4_e2m1fn` |
| `F6_E2M3` | 6 | `float6_e2m3fn`, packed | [zarr-extensions](https://github.com/zarr-developers/zarr-extensions/tree/main/data-types/float6_e2m3fn) | `float6_e2m3fn` |
| `F6_E3M2` | 6 | `float6_e3m2fn`, packed | [zarr-extensions](https://github.com/zarr-developers/zarr-extensions/tree/main/data-types/float6_e3m2fn) | `float6_e3m2fn` |

These are the library's data types (its `Dtype`), all of them. A Zarr data type of
zarr-extensions is used only where its definition is the library's type bit for bit, as the
library reads it into PyTorch (`safetensors/torch.py`): `F8_E5M2` is `torch.float8_e5m2`, which
has infinities, as zarr-extensions' `float8_e5m2` has. `F8_E4M3` is `torch.float8_e4m3fn`, which
has none: the bytes `0x78` to `0x7E` are the finite numbers 256 to 448, where zarr-extensions'
`float8_e4m3` reads infinity and NaNs. It is refkv's own data type,
[§3.1](#31-the-refkvfloat8_e4m3fn-data-type).

The fill value is the data type's zero: `false` for `bool`, `0` for a number (a float's too),
`[0, 0]` for `complex64`; `float8_e8m0fnu`, a power of two with no zero, has `"NaN"`. No chunk of
a tensor is missing, but those of a tensor of size 0.

### 3.1 The `refkv.float8_e4m3fn` data type

<a id="datatype-refkv-float8_e4m3fn"></a>`refkv.float8_e4m3fn` is an 8-bit floating-point data
type, the E4M3 format of the OCP 8-bit floating point specification (OFP8, 2023), which
`ml_dtypes` and PyTorch call `float8_e4m3fn` ("finite"):

- **Name:** `"refkv.float8_e4m3fn"`, with no configuration.
- **Bits:** `0bSEEEEMMM`: a sign bit, 4 exponent bits with a bias of 7, and 3 mantissa bits.
  A biased exponent of 0 is a subnormal number, `(−1)^S · 2^−6 · M / 8`; otherwise the number is
  `(−1)^S · 2^(E − 7) · (1 + M / 8)`. There are no infinities: `0x7F` and `0xFF`
  (`S.1111.111`) are NaN, and the largest finite number is 448 (`0x7E`).
- **Fill value:** as Zarr v3 core's floating-point types: a JSON number, which MUST be exactly
  representable; `"NaN"`, the bits `0x7F`; or a hexadecimal string `"0xNN"`, the bits. The
  strings `"Infinity"` and `"-Infinity"` are not allowed, since there is no such value.
- **Codecs:** with `bytes`, each element is one byte and `endian` has no effect; with
  `packbits`, it is 8 bits.
- **Readers:** a Python reader maps it to `ml_dtypes.float8_e4m3fn`, as refkv's zarr extra does
  (`refkv.zarr.dtypes`). TensorStore has the same type under the name `float8_e4m3fn`, which
  zarr-extensions does not define; zarr-extensions' `float8_e4m3` is the IEEE-style E4M3, with
  infinities, a different type.

### 3.2 Packed data types

`F4`, `F6_E2M3` and `F6_E3M2` have `k` of 4 and 6 bits: the buffer holds a tensor's elements as
one sequence of bits, element `i` its bits `[i · k, (i + 1) · k)`, and bit `j` of the sequence is
bit `j mod 8` (from the least significant) of the data's byte `⌊j / 8⌋`. For `F4` this is
PyTorch's `float4_e2m1fn_x2`, two elements a byte with the first in bits 3 to 0, which the
library writes (its header's shape counts elements, not bytes). It is the order of
zarr-extensions' [`packbits`](https://github.com/zarr-developers/zarr-extensions/tree/main/codecs/packbits)
codec with `padding_encoding` `"none"`, which decodes such a tensor's chunks
([§4.2](#42-the-arrays)). No writer of `F6_E2M3` or `F6_E3M2` tensors was found; the library
defines their bits, and this order is the one it gives `F4`.

## 4. The hierarchy

The hierarchy is a group at the root: the root `zarr.json` is
`{"zarr_format": 3, "node_type": "group", "attributes": A}`, where `A` has `zarr_conventions`
and `refkv_zarrified` ([§1](#1-declaration)) and nothing else. Each presented tensor is an array
at its path.

### 4.1 Paths

A tensor's **path** is its name, its `/` separating Zarr node names: `model.layers.0.weight`
is the root's child of that name, and `encoder/conv/kernel` the array `kernel` of the group
`encoder/conv`. A tensor is **presented** unless:

- its name is not a path of node names: a part between two `/` (or before the first, or after
  the last) is empty, `.` or `..`, starts with `__`, or is `zarr.json` (reason `name`);
- its path's first node name is `refkv_source` (reason `reserved`);
- its path is a proper prefix, ending before a `/`, of another tensor's name, which makes it a
  group (reason `path`).

Every proper prefix of a presented tensor's path that ends before a `/` is a group, with the
attributes `{}`. A tensor that is not presented is in the root's source metadata, with its reason
([§5.1](#51-the-root)), and its data stays in the source's bytes, which the hierarchy references
([§14](#14-the-sources-bytes)).

### 4.2 The arrays

<a id="type-safetensorsarray"></a>**`SafetensorsArray`**, a presented tensor's `zarr.json`: an
[`ArrayDocument`](#type-arraydocument) with these members:

| member | type | presence | value |
|---|---|---|---|
| `shape` | array of integer | required | the entry's `shape` |
| `data_type` | string | required | the Zarr data type of [§3](#3-data-types) |
| `chunk_grid` | object | required | regular, its chunk shape the cut of [§8.3](#83-chunks) |
| `fill_value` | as the data type | required | the data type's zero ([§3](#3-data-types)) |
| `codecs` | array of object | required | `[{"name": "bytes", "configuration": {"endian": "little"}}]` for a data type of more than 8 bits; `[{"name": "bytes"}]` for one of 8; `[{"name": "packbits", "configuration": {"padding_encoding": "none"}}]` for a packed one ([§3.2](#32-packed-data-types)) |
| `dimension_names` | array of string | required | `dim_0`, `dim_1`, … `dim_{r−1}`, `r` the tensor's rank (NumPy's and xarray's names for unnamed axes) |
| `attributes` | object | required | `{}` ([§1](#1-declaration)) |

A value of the array at index `i` is the tensor's element at index `i`, as the library reads it.

## 5. Source metadata

The root's source metadata `S` ([§10](#10-attributes)) is a
[`SafetensorsRoot`](#type-safetensorsroot), translated by
[§12](#12-source-metadata-as-json). Everything else the file holds is
in its bytes, which the hierarchy references at `refkv_source/file`
([§14](#14-the-sources-bytes)).

### 5.1 The root

<a id="type-safetensorsroot"></a>**`SafetensorsRoot`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `header_length` | integer | required | `N` |
| `metadata` | object of string | when the header has `__metadata__` | its members, in the header's order |
| `tensors` | array of [`SafetensorsTensor`](#type-safetensorstensor) | required | the header's tensors, in its order |

<a id="type-safetensorstensor"></a>**`SafetensorsTensor`**, a tensor:

| member | type | presence | value |
|---|---|---|---|
| `name` | string | required | its name |
| `dtype` | string | required | its entry's `dtype` |
| `shape` | array of integer | required | its entry's `shape` |
| `data_offsets` | array of integer | required | its entry's `data_offsets` |
| `extra` | object | when its entry has other members | those members, in its order, as written |
| `path` | string | when presented | its array's path ([§4.1](#41-paths)) |
| `reason` | string | when not presented | why ([§4.1](#41-paths)): `name`, `reserved` or `path` |

## 6. Example

A safetensors file at `https://example.org/model.safetensors` (the fixture
`formats/safetensors/fixtures/st_two.safetensors`) holds a `2 × 3` float32 tensor `weight` and a
`3`-element bfloat16 tensor `bias`, with the metadata `{"format": "pt"}`: an 8-byte length, a
152-byte header (the library's, padded to a multiple of 8), then 24 bytes of `weight` and 6 of `bias`. Its root `zarr.json` has these
attributes:

```json
{
  "zarr_conventions": [{
    "uuid": "15e7ce39-d4ca-4514-8144-6e19d2a0341b",
    "schema_url": "https://d-v-b.github.io/refkv/conventions/safetensors/schema.json",
    "spec_url": "https://d-v-b.github.io/refkv/conventions/safetensors/",
    "name": "refkv_zarrified",
    "description": "The Zarr layout of a safetensors source zarrified by refkv, and the source's metadata"
  }],
  "refkv_zarrified": {
    "profile": "safetensors",
    "version": 0,
    "source": {"url": "https://example.org/model.safetensors", "size": 190},
    "safetensors": {
      "header_length": 152,
      "metadata": {"format": "pt"},
      "tensors": [
        {"name": "weight", "dtype": "F32", "shape": [2, 3], "data_offsets": [0, 24], "path": "weight"},
        {"name": "bias", "dtype": "BF16", "shape": [3], "data_offsets": [24, 30], "path": "bias"}
      ]
    }
  }
}
```

The array `bias/zarr.json`:

```json
{
  "zarr_format": 3,
  "node_type": "array",
  "shape": [3],
  "data_type": "bfloat16",
  "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [3]}},
  "chunk_key_encoding": {"name": "default", "configuration": {"separator": "/"}},
  "fill_value": 0,
  "codecs": [{"name": "bytes", "configuration": {"endian": "little"}}],
  "dimension_names": ["dim_0"],
  "attributes": {}
}
```

Its one chunk, `bias/c/0`, is the range `(184, 6)` of source 0: `8 + 152 + 24`.

## 7. What the layout does not express

This section is informative.

- **Sharded checkpoints.** A large model is several files, `model-00001-of-00004.safetensors`
  and so on, with a `model.safetensors.index.json` that maps each tensor's name to its file. The
  file form zarrifies one of them; the store form ([§9](#9-the-store-form)) zarrifies a store of
  them as one group, a group per shard. A model's tensors are not also gathered by name across
  its shards: the index, which the store form checks and keeps, says which shard holds each.
- **Readers of the data types.** zarr-python 3.4 has no `bfloat16`, `float8_*`, `float4_*` or
  `float6_*` data types, and no `packbits` codec: refkv's zarr extra registers them, through
  `ml_dtypes` (`refkv.zarr.dtypes`, `refkv.codecs.packbits`). TensorStore 0.1.86 reads
  `bfloat16`, the `float8_*` types of zarr-extensions and `float4_e2m1fn` with the `bytes` codec,
  but not `refkv.float8_e4m3fn` (it names that type `float8_e4m3fn`), the `float6_*` types, or
  `packbits`. A tensor's data type is also in the root's source metadata, as the file names it.
- **The header's text.** Its spacing, its padding, its members' order and the place of
  `__metadata__` are in the file's bytes, not in the layout.
- **Model structure.** The names' dots (`model.layers.0.mlp.up_proj.weight`) are a framework's
  module path; the layout keeps each name whole, as one node, rather than guess a hierarchy from
  them.
- **Survey.** The design was checked against the headers of ten public files on the Hugging Face
  Hub (2026-11-01, over range reads): GPT-2, Qwen2.5-0.5B (`BF16`), a FP8 checkpoint of it
  (`BF16` and `F8_E4M3`), BERT, all-MiniLM-L6-v2, DINOv2, Whisper, a VAE and a timm ResNet. Their
  headers start with `{"`, two have an `N` that is not a multiple of 8, one lists its tensors in no
  order of their data, one has scalars (shape `[]`), and none names a tensor with a `/`.

# Part 2. The profile

The safetensors profile of [spec/zarrify.md](../../spec/zarrify.md) is [§8](#8-safetensors-profile) of
this document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 8. safetensors profile

### 8.1 Signature

The input is a safetensors file, which its **signature**
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/safetensors/profile.json](../../formats/safetensors/profile.json), before the TIFF profile's) chose: `H` has
at least 10 bytes; the `u64` at byte 0, little-endian, is at least 2 and at most 100000000; byte 8
is `{` (0x7B); and byte 9 is `"`, `}`, or a space, tab, line feed or carriage return. (Its
precedence is before TIFF's because a header of 2771273 bytes starts with `II*\0`, TIFF's
signature; a TIFF file, whose first IFD is not at offset 0, never has byte 8 `{` with bytes 4–7
zero.)

The profile reads the file's first `min(size, 65536)` bytes, which hold the length and, in
every file of the survey, the header; then the rest of a longer header. It reads no tensor's
data, but for the edge chunks it copies ([§8.3](#83-chunks)).

### 8.2 Checks

The input is rejected unless all of these hold, checked in this order:

- **Length:** the file has at least 8 bytes.
- **Limit:** `N` is at most 100000000, the library's limit (`MAX_HEADER_SIZE`).
- **Header:** `8 + N` is at most the file's size.
- **Text:** the header is UTF-8.
- **Start:** the header starts with `{`.
- **JSON:** the header is JSON (RFC 8259, with its trailing spaces), whose objects have no member
  twice ("Duplicate keys are disallowed", the format), and it is an object. It is read as deep as
  it nests within the caller's `json_depth` (256 unless the caller sets it,
  [spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): a header nested deeper refuses the
  file, naming the limit, whatever else it holds (a member twice, a number out of binary64's range,
  text that is not JSON), and one read with it raised reads in full, or is refused for what else it
  holds.
- **Metadata:** `__metadata__`, when present, is an object whose values are strings.
- **Entries:** every other member's value is an object with the members `dtype`, a string;
  `shape`, an array of integers from 0 to 2^53 − 1; and `data_offsets`, an array of two such
  integers.
- **Data types:** each tensor's `dtype` is one of [§3](#3-data-types)'s.
- **Offsets:** taken in the order of their `data_offsets`, `[begin, end]` (and of the header,
  for equal ones), each tensor's `end` is at least its `begin`, and its `begin` is the previous
  tensor's `end` (0 for the first): no overlap, and no gap.
- **Size:** in the same order, each tensor's `e · k` is a multiple of 8, and `end − begin` is
  `e · k / 8`, computed exactly.
- **Buffer:** the last tensor's `end` (0 for none) is the buffer's size, `size − 8 − N`.

The library's reader checks the same, but for three rules its README states and its reader does
not test: **Start** (it reads a header that starts with spaces, which the signature never
chooses); a member written twice, of which it keeps the last; and the limit of 2^53 − 1 on
integers, where it takes any 64-bit one (no file can hold a buffer that large). A file with no
tensors is accepted: its hierarchy is the root alone.

### 8.3 Chunks

A presented tensor's data is `B` contiguous bytes at offset `v = 8 + N + begin`, its elements in
C order. Every chunk of the tensor is present. A tensor of `k ≥ 8` bits is cut as
[the convention §13](#13-source-values-as-arrays) cuts contiguous values of its
shape, with elements of `k / 8` bytes and the **chunk limit 2^20 bytes** (1 MiB). A tensor of
rank 0 is one chunk, `<path>/c`, the range `(0, v, k / 8)`; a tensor of size 0 has none.

A packed tensor ([§3.2](#32-packed-data-types)) is cut as contiguous values of its shape with
elements of one byte, the same limit: each chunk is a run of the elements `[s, s + m)` of the
tensor, of a chunk shape of `C` elements. When `s · k` is a multiple of 8 for every chunk, the
chunk is the bytes `[v + s · k / 8, v + (s + m) · k / 8)`, padded with zero bytes to
`⌈C · k / 8⌉`. Otherwise the tensor is one chunk, its whole data, of the chunk shape `shape` (each
size at least 1).

<a id="type-safetensorschunk"></a>**`SafetensorsChunk`**, the chunk that starts `o` bytes into
the data and holds `l` of its bytes, padded with `p` zero bytes
([the convention §13](#13-source-values-as-arrays); `p` is 0 but for an edge chunk
along the cut axis):

| part | range | presence | value |
|---|---|---|---|
| the values | source range `(0, v + o, l)` | required | the chunk's bytes in the file |
| the padding | source range `(1, 0, p)` | optional | when `p > 0`: the first `p` bytes of the output's **zero data source** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), which holds as many zero bytes as the most padding any reference of the output holds |

Where [the convention §13](#13-source-values-as-arrays) copies the chunk (its
reference, with the padding as a literal range, would not fit in a payload), it is instead
`bytes`: the `l` bytes and the `p` zero bytes. The output's source table is source 0,
followed by the zero data source when a reference is padded.

The archive has no other entries than the groups' and the arrays' `zarr.json`, the arrays'
chunks, and `refkv_source/file` ([the convention §14](#14-the-sources-bytes)).

### 8.4 Summary

This section is informative. Both implementations print a one-line JSON summary, with these
members:

| member | value |
|---|---|
| `tensors` | each presented tensor's `{"path", "dtype", "dataType", "shape", "chunkShape", "chunks"}`, in the header's order |
| `unpresented` | the tensors not presented, a count by reason |

### 8.5 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the parser returns a **description** of the file: what it found of the header, in the format's
own terms, for a projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)), which give each tensor's bytes. Its
JSON Schema is [safetensors/description.json](description.json). It holds none of an
output's decisions: which tensors are presented and why the others are not, their paths and the
groups they make ([§4.1](#41-paths)), each array's data type, fill value, chunks and codecs
([§3](#3-data-types), [§4.2](#42-the-arrays), [§8.3](#83-chunks)) and the source metadata
([§5](#5-source-metadata)) are the projection's. Those decisions are refkv's **plan** of the file,
made from the description alone by the function the convention's projection calls
(`safetensors::plan::plan` in the Rust core); a layout that wants another hierarchy makes its own
from the description. It is a JSON object with these members:

| member | value |
|---|---|
| `header_length` | the header's length `N`, the file's first 8 bytes ([§2](#2-the-safetensors-format)) |
| `metadata` | the header's `__metadata__`, its strings as written; null without one |
| `tensors` | each tensor in the order the header writes them: `name`, its member's name; `dtype`, `shape` and `data_offsets`, its entry's; and `extra`, its entry's other members, where it has any |
| `elements` | the IR's elements: `length`, `header`, and `tensors`, each tensor's data element in the order of `tensors`, null for a tensor of no bytes |

Every tensor of the header is there, those [§4.1](#41-paths) does not present among them: a header
that fails a check of [§8.2](#82-checks) rejects the file before the description.

## 9. The store form

The store form zarrifies a store input ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) of
safetensors files, such as a model's repository: its **shards** (the objects whose keys end in
`.safetensors`, at any depth), the **indexes** of sharded checkpoints (keys ending in
`.safetensors.index.json`), and the **configurations** beside them (an object `config.json` in a
directory that holds a shard). The store chooses it when its root has none of the other store
profiles' keys and some key ends in `.safetensors` ("Choosing the profile").

### 9.1 The hierarchy

The root is a group, which declares the convention ([§1](#1-declaration)) with the store's source
metadata of [§9.2](#92-source-metadata) as `"safetensors"`, and `source.url` the store URL. Each
**presented** shard is a group at its key: `model-00001-of-00048.safetensors`, or
`unet/diffusion_pytorch_model.safetensors`, below a group per directory above it (attributes
`{}`). A shard's group declares the convention with the shard's own source metadata, its
[`SafetensorsRoot`](#type-safetensorsroot), and holds its tensors at their paths, as the file form
lays them out at the root ([§4](#4-the-hierarchy)): the array of the tensor `layers.0.w` of the
shard `model-00001-of-00048.safetensors` is `model-00001-of-00048.safetensors/layers.0.w`.

A shard is presented unless:

- its header fails one of [§8.2](#82-checks)'s checks: its reason is the check's message;
- a segment of its key starts with `__` or is `zarr.json`, or its first segment is
  `refkv_source`: its reason starts `name:` or `reserved:`;
- its key is another shard's directory (a store may hold the keys `a` and `a/b`): its reason
  starts `path:`.

The store is not rejected for a shard that is not presented: the shard is listed with its reason,
and referenced whole, as an other object ([§9.4](#94-chunks-and-sources)).

### 9.2 Source metadata

<a id="type-safetensorsstore"></a>**`SafetensorsStore`**, the root's `S`:

| member | type | presence | value |
|---|---|---|---|
| `files` | array of object | required | every shard, in key order: `{"key", "path"}` when presented, `{"key", "reason"}` when not |
| `indexes` | array of object | when the store has an index | each index, in key order: `{"key", "agrees", "metadata"?, "problems"?, "problem_count"?}`, or `{"key", "problem"}` when it is not a JSON document of [spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents) |
| `configs` | array of object | when the store has a configuration | each configuration, in key order: `{"key", "config"}`, its value as written, or `{"key", "problem"}` |

An index's `metadata` is its member of that name, as written. It **agrees** when its `weight_map`
is an object that maps every tensor of the presented shards in its directory, and only those, to
the file name of the shard that holds it; otherwise `problems` gives the first 20 disagreements and
`problem_count` their number. The shards' headers decide the hierarchy; an index never does.

### 9.3 Reading and checks

The store form reads, in one batch, every shard's first `min(size, 65536)` bytes and every index
and configuration whole (one past the caller's `json_bytes` or `json_depth`, 2^24 bytes and 256
unless the caller sets them, [spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits), refuses the
store, naming it: none is left out to stay within them); then, in a
second batch, the rest of every header longer than the first read. Each shard's header is checked
as [§8.2](#82-checks) checks a file's, each failure the shard's reason, but for a header past
`json_depth`, which refuses the store, naming the limit. A shard's tensors' data is never read.

### 9.4 Chunks and sources

A presented shard's tensors are cut into chunks as [§8.3](#83-chunks) cuts a file's, each chunk a
range of the shard's object (its offsets the file form's), its padding a range of the output's zero
data source; no chunk is copied. Every object of the store that is not empty (every shard,
presented or not, since no chunk references a shard whole; an index or a configuration; and every
other file, such as a tokenizer, a README or code) is referenced whole at `refkv_source/objects/<k>`, and the keys
of the empty objects and of those the listing ignored are the members `empty` and `ignored` of
`refkv_source`'s source metadata, which then declares the convention, each only when it is not
empty ([the convention §14](#14-the-sources-bytes)). As the
SAFE profile's, the url sources are one per object that some reference uses, and the zero data
source follows them.

### 9.6 Summary

This section is informative. The summary has `shards` (each presented shard's `{"key",
"tensors"}`), `unpresented` (the shards not presented), `chunks` and `others` (the objects
referenced whole).

### 9.7 The description

This section is not part of the convention: nothing it specifies is written in an output. Beside the
IR, the store form's parser returns a **description** of the store, of the same JSON Schema
([safetensors/description.json](description.json), its definition `store`). It holds
none of an output's decisions: which shards are presented and why the others are not
([§9.1](#91-the-hierarchy)), the groups their keys make, whether an index agrees with the shards
([§9.2](#92-source-metadata)), and which objects are referenced whole ([§9.4](#94-chunks-and-sources))
are refkv's plan of the store (`safetensors::plan::plan_store`), which the projection makes from the
description and the listing. It is a JSON object with these members:

| member | value |
|---|---|
| `shards` | each shard, in key order: `key`; `object`, its object's element; and `header`, its header's description as [§8.5](#85-the-description) gives a file's, with its elements ([safetensors's source model](source-model.md#the-store-ir)), or `error`, the message of the first check of [§8.2](#82-checks) it fails |
| `documents` | each index and configuration the store form reads ([§9.3](#93-reading-and-checks)), in key order: `key`; `object`, its object's element; and `json`, the document as parsed, as text (its integers and strings as written, its members in order), or `error`, why it is not a JSON document of [spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents) |
| `ignored` | the keys the listing ignored, where there are any |

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 10. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares this
convention, in an output refkv's profiles write. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in the
store form ([§9](#9-the-store-form)), a presented shard's group and `refkv_source`. A node that
declares it has, in its attributes, the members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on any other node |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "safetensors", "version": N, "source": {"url": "<U>", "size": Z}, "safetensors": S}
```

(`size` for a file only) and on any other node `{"safetensors": S}`. `N` is the convention's
version, and `S` is the node's **source metadata**, an object whose content [§5](#5-source-metadata)
and [§9.2](#92-source-metadata) specify: what the file's header holds, or the store's shards,
indexes and configurations, translated by [§12](#12-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"safetensors"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"safetensors"` | [`SafetensorsRoot`](#type-safetensorsroot) or [`SafetensorsStore`](#type-safetensorsstore) | required | `S`, the root's source metadata: a file's `SafetensorsRoot`, or the store form's `SafetensorsStore`. It always has at least one member |

<a id="type-nodeproperty"></a>**`NodeProperty`**, any other node's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"safetensors"` | [`SafetensorsRoot`](#type-safetensorsroot) or object | required | `S`, the node's source metadata, which has at least one member: a presented shard's `SafetensorsRoot`, or `refkv_source`'s `{"empty": E, "ignored": I}` ([§14](#14-the-sources-bytes)) |

<a id="type-source"></a>**`Source`**:

| member | type | presence | value |
|---|---|---|---|
| `url` | string | required | `U`, the URL of the source: of the file for a file, and of the store, ending in `/`, for the store form |
| `size` | integer | optional | `Z`, the file's size in bytes, after `url`: present for a file input ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and absent for the store form ([§14](#14-the-sources-bytes)) |

There are no other members. The property holds no time and nothing about the program that
made the hierarchy, so that two conforming producers make equivalent
hierarchies from the same source. A separate convention records the program, on the root
only: [spec/provenance.md](../../spec/provenance.md), whose member and CMO are not part of the output.

**Other attributes.** A node's attributes MAY hold members of other conventions beside a
`Declaration`, and their CMOs in `zarr_conventions`, also where this convention's layout says the
node's attributes are a `Declaration` and nothing else ([§1](#1-declaration)); that layout is what
a producer of the convention writes. A reader ignores the members it does not know, and the
convention's JSON Schema accepts them without checking them.

**The source metadata node.** The group `refkv_source`, a child of the root, is the source
metadata node. OME-NGFF readers ignore it. Producers SHOULD store its documents so that a reader
fetches them only when it opens the node (refkv writes them with the chunks, not with the
documents read when an archive is opened). The node's `zarr.json` exists only when it has source
metadata, which only the store form's has: a store's `empty` and `ignored` keys
([§14](#14-the-sources-bytes)), with which it declares the convention. The references to the
source's bytes are under it too, as keys that are not nodes ([§14](#14-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where this convention places them:

| member | defined by | on |
|---|---|---|
| `zarr_conventions` | [`Declaration`](#type-declaration) | nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to (the header's
`__metadata__`, an entry's other members, an index's `metadata`, a configuration), so it can
neither collide with nor masquerade as the target formats' metadata.

## 11. Arrays

Every array's `zarr.json` is a [`SafetensorsArray`](#type-safetensorsarray)
([§4.2](#42-the-arrays)), an `ArrayDocument`:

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
value): only a tensor of size 0 has none ([§3](#3-data-types)).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis |
| `data_type` | string | required | a Zarr v3 data type, which the convention gives ([§3](#3-data-types)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | the data type's zero ([§3](#3-data-types)): `false` for `bool`, `0` for a number, `[0, 0]` for `complex64`, `"NaN"` for `float8_e8m0fnu` |
| `codecs` | array of object | required | the codecs below, in their order |
| `dimension_names` | array of string | required | the axes' names, in order (`dim_0`, `dim_1`, …, [§4.2](#42-the-arrays)) |
| `attributes` | object | required | `{}` |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | `{}`, or the members the convention gives: a [`Declaration`](#type-declaration) when the group declares the convention ([§10](#10-attributes)) |

`SafetensorsArray` names the members it gives (`shape`, `data_type`, `chunk_grid`'s chunk shape,
`fill_value`, `codecs`, `dimension_names` and `attributes`); the members it does not name are as
here.

**Codecs.** `codecs` is one codec:

| codec | when |
|---|---|
| `{"name": "bytes"}` (no `configuration`) | a 1-byte data type |
| `{"name": "bytes", "configuration": {"endian": "little"}}` | a larger data type |
| `{"name": "packbits", "configuration": {"padding_encoding": "none"}}` | a data type of fewer than 8 bits ([§3.2](#32-packed-data-types)): zarr-extensions' bit packing, not TIFF's PackBits |

**Codec names.** Every codec the convention names is one that a reader of Zarr v3 finds by its
name: zarr-python's own, or the zarr-extensions registry's. This table lists them, one row per
codec, by name:

| codec | whose name | its Python package |
|---|---|---|
| `bytes` | zarr-python | zarr-python |
| `packbits` | zarr-extensions | refkv |

refkv's Python package provides `packbits` to zarr-python through the `zarr.codecs` entry points.

## 12. Source metadata as JSON

[§5](#5-source-metadata) and [§9.2](#92-source-metadata) list, for each node, the source's fields
and how each becomes a member of `S`. Unless they say otherwise:

- **Names.** A field's member is named as the format names the field, and members appear in the
  order the section lists them. A field the source does not have is absent (not `null`). The order
  of an object's members is not significant: producers compare JSON values
  ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)), and a JavaScript producer
  cannot keep integer-like names in place.
- **Values.** The one value translated from the file's bytes, `header_length`, is a JSON integer
  (an optional `-` and decimal digits, without a fraction or an exponent) of its exact value,
  whatever its magnitude, within its field's width (a `u64`).

Producers compare these as JSON values: numbers by their values (an integer exactly, every digit),
strings by their characters ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).

An integer past 2^53 − 1 in magnitude has more digits than a binary64
value holds, so a consumer that needs its exact value parses integers as
big integers. In JavaScript, `JSON.parse` with a reviver that turns into a
`BigInt` only a number whose source text (`context.source`) matches
`^-?(0|[1-9][0-9]*)$` and that lies outside −(2^53 − 1) to 2^53 − 1 (any
other number, one with a fraction or an exponent among them, stays a
binary64); an engine whose `JSON.parse` gives a reviver no source text needs
a lossless JSON parser instead. Python's `json` module reads every integer
exactly.

Members copied from a JSON document of the source (the header's, an index's, a configuration's)
are copied as JSON values, not translated: their numbers are read as
[spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents) says. A number written as an integer (no
fraction or exponent) is copied exactly, every digit, even beyond 2^53 − 1, and written back so;
any other number is its binary64 value. Where the convention uses a number in the layout, it uses
the binary64 value.

## 13. Source values as arrays

This convention keeps no source value as an array of `refkv_source`, but a tensor's array is its
data cut as contiguous values are ([§8.3](#83-chunks)), with elements of `k / 8` bytes (one byte
for a packed tensor) and the chunk limit `L` = 2^20 bytes:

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

## 14. The source's bytes

The convention's hierarchy references the bytes it was made from, under `refkv_source`, and
records nothing of how a producer read them: no structure of the source beyond what the
convention presents. A reader that wants a value the hierarchy does not present reads it from
those bytes, by the format. Which entries hold them depends on the input
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), [§1.4](../../spec/zarrify.md#14-store-inputs)):

- **A file.** The entry `refkv_source/file` is a reference whose single range is `(0, 0, Z)`,
  the whole file, `Z` its size, and the root's [`Source`](#type-source) has the member `size`,
  `Z`. There is no such entry when `Z` is 0.
- **A store**, the store form ([§9](#9-the-store-form)). Every object whose size `s` is not 0,
  and that no other entry of the hierarchy references whole (by a range of that object from 0, of
  `s` bytes), is the entry `refkv_source/objects/<k>`, `k` its key escaped (below), a reference
  whose single range is the whole object. The keys of the objects of size 0 are the member `empty`
  of `refkv_source`'s source metadata ([§10](#10-attributes)), and the keys the listing ignores
  and records ([spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs)) its member `ignored`, each in
  ascending order of their UTF-8 bytes, and each present only when it is not empty. So every
  object of the store is referenced whole, in one range, by an entry, or named in `empty`, and the
  listing is recovered from the hierarchy.

<a id="table-source"></a>**The source's entries**, under `refkv_source`
([docs/contributing/format-documents.md §5](../../docs/contributing/format-documents.md#5-layout-tables)):

| prefix | type | structure | description |
|---|---|---|---|
| `refkv_source/zarr.json` | group | [`GroupDocument`](#type-groupdocument), attributes a [`Declaration`](#type-declaration) | the source metadata node ([§10](#10-attributes)), the store form's, present when it has source metadata: at least its `empty` or `ignored` member |
| `refkv_source/file` | object | the reference `(0, 0, Z)` | a file's bytes, whole; present when `Z` is not 0 |
| `refkv_source/objects/<k>` | object | the reference `(i, 0, s)`, `i` the object's source | an object of the store form that no other entry references whole, and whose size `s` is not 0 |

**Escaping.** A last segment that a Zarr reader would take for a node's document does not end a
key under `refkv_source/objects/`: when the last segment of `k` is `zarr.json`, `.zarray` or
`.zgroup` followed by any number (zero included) of `~`, one `~` is appended to it. So
`zarr.json` is kept at `refkv_source/objects/zarr.json~`, `a/.zgroup` at
`refkv_source/objects/a/.zgroup~`, and `zarr.json~` at `refkv_source/objects/zarr.json~~`. The
escape is one to one: a key whose last segment is one of these names followed by at least one
`~` is the object's key with one `~` removed, and every other key is the object's. No Zarr v3 or
Zarr v2 reader then opens a node under `refkv_source/objects/`, and none opens one at
`refkv_source/file`.

**Checking the source** (informative). The source an archive references may change after it is made:
a file re-published under one name, an object of a store replaced. The source table pins each of
these references' sources ([spec/refkv.md §5.1](../../spec/refkv.md#51-pins)): a file input's with its size,
and its strong ETag when every response gave the same one ([spec/zarrify.md
§1.2](../../spec/zarrify.md#12-input)); a store's objects with their sizes alone ([spec/zarrify.md
§1.4](../../spec/zarrify.md#14-store-inputs)). A reader that reads any range of a pinned source, a chunk's
or this entry's, fails rather than return the bytes of a source whose pin no longer holds; but a
size pin does not tell apart two objects of one size. **An object pinned by its size alone and
replaced by another of the same size is detected only in an archive made with checksums**
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), **Checksums**), which carries the CRC-32C of each
referenced range, `refkv_source/file`'s and each `refkv_source/objects/<k>`'s among them: reading
that entry whole checks the whole file, or object, against the bytes the archive was made from,
which a size pin does not, and which no ETag gives for a local file or for a server that sends none.
refkv's `refkv.build.read_source`, which re-parses a file input for what the convention does not
present, compares the file's size with the one the root records. To detect such a replacement, make
the archive with checksums.

These entries are references, not nodes. No node of the presented hierarchy is at `refkv_source`
or below it: a tensor or a shard whose path would be one is not presented, its reason `reserved`
([§4.1](#41-paths), [§9.1](#91-the-hierarchy)).
