# netCDF3

The Zarr layout of a netCDF3 file: an array per variable, with the file's and the variables'
attributes and the variables' dimension names, so that xarray reads a zarrified netCDF3 file as it
reads the file itself. The rules it shares with refkv's other conventions are stated for it in
[Part 3](#part-3-the-conventions-general-rules). How refkv produces this
layout as a reference store, which files it reads and which inputs it rejects, is the netCDF3
profile, [Part 2](#part-2-the-profile) below.

The format is the netCDF classic format in its three versions: the classic format (CDF-1) and the
64-bit offset format (CDF-2) of the NetCDF Users Guide's "File Format Specification", and the
64-bit data format (CDF-5) of PnetCDF's "CDF-5 file format specification", which netCDF-C 4.4 and
later also read and write. They are cited here as "the format specification". The netCDF-C library
(`libsrc/v1hpg.c`, `libsrc/nc3internal.c`) is cited by its source files where it fixes what the
specification leaves open.

Convention version: 0 (until release, [§1](#1-declaration)) · UUID: `b708fd91-025a-4c2e-91e2-543503ea163a` ·
Schema: [schema.json](schema.json)

Changes: [changes/netcdf3/](changes/), one file per change.

Added 2026-11-20.

This document has three parts ([docs/contributing/format-documents.md §1](../../docs/contributing/format-documents.md#1-parts)).

Like HDF5's and HDF4's, a netCDF3 file's variables are not images: the hierarchy holds no OME-NGFF
metadata.

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119. Numbers follow [spec/zarrify.md §1.3](../../spec/zarrify.md#13-arithmetic) (IEEE 754 binary64,
correctly rounded). The convention is held to two requirements:

1. **Reconstruction.** A reader of the hierarchy can recover all the information of the source: its
   data, its metadata, and every other value it holds, whether or not the layout uses it. The
   hierarchy references the source's bytes, whole ([§12](#12-the-sources-bytes)), so what the layout does not
   present is read from them, by the format's own specification.
2. **Efficiency.** The hierarchy reads well: small typed metadata is JSON, in attributes; metadata
   that is large, or that grows with the data, is on the source metadata node ([§8](#8-attributes)), which a reader only opens when it wants
   it; and values are referenced where the source holds them, copied only when they are scattered
   or must be reordered.

# Part 1. The convention

## Layout

| prefix | type | description |
|---|---|---|
| `zarr.json` | group | the file ([§2](#2-the-hierarchy)): its attributes, and the declaration with the root's source metadata ([§6.1](#61-the-root)) |
| `<name>/zarr.json` | array | a variable ([§3](#3-variables)), with its attributes and its source metadata ([§6.2](#62-variables)) |
| `<name>/c/<coords>`, `<name>/c` | chunk | a chunk of a variable's array ([§3.2](#32-chunks)); `<name>/c` for a variable of rank 0 |
| `refkv_source/file` | object | the file's bytes, whole: the reference `(0, 0, Z)`, `Z` the file's size, present when `Z` is not 0 ([the source's entries](#table-source)) |

| placeholder | value |
|---|---|
| `<name>` | the variable's name ([§2](#2-the-hierarchy)) |
| `<coords>` | the chunk's grid coordinates, in decimal, one key segment each |

## 1. Declaration

The root and every variable's array declare the convention
([docs/contributing/format-documents.md §2](../../docs/contributing/format-documents.md#2-declaration)). Its CMO is:

```json
{
  "uuid": "b708fd91-025a-4c2e-91e2-543503ea163a",
  "schema_url": "https://d-v-b.github.io/refkv/conventions/netcdf3/schema.json",
  "spec_url": "https://d-v-b.github.io/refkv/conventions/netcdf3/",
  "name": "refkv_zarrified",
  "description": "The Zarr layout of a netCDF3 source zarrified by refkv, and the source's metadata"
}
```

<a id="type-conventionmetadata"></a>**`ConventionMetadata`**, the CMO:

<!-- generated:cmo-type -->
| member | type | presence | value |
|---|---|---|---|
| `uuid` | string | required | `"b708fd91-025a-4c2e-91e2-543503ea163a"`, the same for every version |
| `schema_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/netcdf3/schema.json"`; at version `N` ≥ 1, `"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/zarrify-netcdf3-v<N>/formats/netcdf3/schema.json"` |
| `spec_url` | string | required | at version 0, `"https://d-v-b.github.io/refkv/conventions/netcdf3/"`; at version `N` ≥ 1, `"https://github.com/d-v-b/refkv/blob/zarrify-netcdf3-v<N>/formats/netcdf3/spec.md"` |
| `name` | string | required | `"refkv_zarrified"` |
| `description` | string | required | `"The Zarr layout of a netCDF3 source zarrified by refkv, and the source's metadata"` |
<!-- /generated -->

There are no other members. The convention's version is in the URLs, and changes as
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**, says.

## 2. The hierarchy

A netCDF3 file is a **header** and then the variables' data ([§7.2](#72-reading)). The header lists
the file's **dimensions**, each a name and a length, at most one of them of length 0, the
**unlimited** dimension; the file's **global attributes**; and its **variables**, each a name, the
dimensions of its axes, in order, its attributes, its type, and where its data begins. A variable
whose first dimension is of length 0 is a **record variable**; any other is a **fixed-size
variable**. The file is flat: the hierarchy's root is the file, its attributes the global
attributes ([§5](#5-attributes)), and its members an array per variable, in the header's order.

A variable is presented at its name, when that is a **node name**: valid UTF-8, not empty, not `.`,
`..` or `zarr.json` (the key of the root's own document), not starting with `__` (which Zarr v3
reserves), without `/`, and not `refkv_source` (reason `reserved`); otherwise it is not presented
(reason `name`). When two variables have one name, the first keeps it, and a later one is not
presented (reason `duplicate`). netCDF-C refuses to write a name that is empty, `.`, `..`, not
UTF-8, holds `/` or repeats another, so a file that has one was written by other software; it
writes `zarr.json`, a name starting with `__` and `refkv_source`. A variable not
presented is listed in the root's source metadata ([§6.1](#61-the-root)), and its bytes are in the
file's, at `refkv_source/file`.

## 3. Variables

A variable's array:

- **Shape:** the lengths of its dimensions, in order; of a record variable, the first is the
  file's **record count** ([§7.3](#73-records)). A variable of no dimensions is a scalar, of shape
  `[]`.
- **Data type** by its type ([§3.1](#31-data-types)).
- **Fill value:** the variable's `_FillValue` attribute, when it is one value of the variable's
  type; else netCDF's default fill value of the type ([§3.1](#31-data-types)). An integer is the
  JSON integer of its value; a float is the encoding of [§5](#5-attributes). Every chunk the
  hierarchy writes holds bytes of the file, so the fill value is read only where a reader reads past
  them; it departs from [§9](#9-arrays)'s fill value 0, as HDF5's and
  HDF4's do, because it is the value netCDF libraries read where a writer wrote nothing.
- **Dimension names:** the names of its dimensions, in order ([§4](#4-dimensions)).
- **Attributes:** the variable's ([§5](#5-attributes)).
- **Codecs:** `bytes`, `{"endian": "big"}` for a type of more than one byte: the format stores
  every value big-endian.

### 3.1 Data types

| type (code) | bytes | Zarr `data_type` | default fill value |
|---|---|---|---|
| `NC_BYTE` (1) | 1 | `int8` | −127 |
| `NC_CHAR` (2) | 1 | `{"name": "null_terminated_bytes", "configuration": {"length_bytes": 1}}` | `""` |
| `NC_SHORT` (3) | 2 | `int16` | −32767 |
| `NC_INT` (4) | 4 | `int32` | −2147483647 |
| `NC_FLOAT` (5) | 4 | `float32` | 9.9692099683868690 × 10^36 |
| `NC_DOUBLE` (6) | 8 | `float64` | 9.9692099683868690 × 10^36 |
| `NC_UBYTE` (7) | 1 | `uint8` | 255 |
| `NC_USHORT` (8) | 2 | `uint16` | 65535 |
| `NC_UINT` (9) | 4 | `uint32` | 4294967295 |
| `NC_INT64` (10) | 8 | `int64` | −9223372036854775806 |
| `NC_UINT64` (11) | 8 | `uint64` | 18446744073709551614 |

The default fill values are netCDF-C's `NC_FILL_*` (`netcdf.h`); the float one is 15 × 2^119,
exact in `float32` and `float64`. Codes 7 to 11 are of CDF-5 alone ([§7.4](#74-checks)).

A variable of `NC_CHAR` is an array of single characters, of its full shape, its last axis among
them, as netCDF-C, netCDF4-python and VirtualiZarr read it; xarray joins the characters of its last
axis into strings when it decodes it, as it does from the file. A `_FillValue` of one character
`c` makes its fill value `""` when `c` is 0, and otherwise the base64 of `c`, the encoding of a
`null_terminated_bytes` value.

### 3.2 Chunks

- **A fixed-size variable**'s data is its values, contiguous, in C order, from its `begin`
  ([§7.2](#72-reading)). They are cut as contiguous values
  ([§11](#11-source-values-as-arrays)) with the chunk limit 2^20 bytes.
- **A record variable** is one chunk per record: its chunk shape is 1 along the record axis and its
  dimensions' lengths along the others, and the chunk at record `r` is the `s` bytes at
  `begin + r × recsize` ([§7.3](#73-records)), `s` the bytes of one record's values. The file
  interleaves the record variables a record at a time, so a record's values of one variable are the
  longest run of them that is one range of the file; a chunk of several records would be several
  ranges. A variable with no records has no chunk, and its chunk shape's first length is still 1.

Every chunk of a record variable, and every chunk of a fixed-size variable but an edge chunk of the
contiguous cut, is one range of the file ([§7.5](#75-chunk-references)).

## 4. Dimensions

A variable's `dimension_names` are its dimensions' names, each as text (UTF-8 if valid, else ISO
8859-1), in order. A dimension of one name is one dimension across the file, as netCDF's are, and a
variable named as a dimension, of rank 1 and of that dimension, is its **coordinate variable**,
which xarray reads as the coordinate of every array that has that dimension. Nothing marks it in
the hierarchy beyond its name and its dimension, as nothing marks it in the file.

A dimension no variable uses is in the root's source metadata alone ([§6.1](#61-the-root)).

## 5. Attributes

An attribute is a name, a type and its values. A node's attributes are, in the header's order, the
global attributes (the root's) or the variable's (its array's), each a member of the node's
attributes, by name, its value as JSON:

| type | JSON |
|---|---|
| `NC_CHAR` | its bytes, the trailing NUL bytes removed, as a text value ([§10](#10-source-metadata-as-json)) |
| an integer type | a JSON integer, exact |
| `NC_FLOAT`, `NC_DOUBLE` | a **float value**: [hdf5.md §6](../hdf5/spec.md#6-attributes)'s encoding, the Zarr v3 fill value of the value in the float data type of its size |

One value is the value; none or several are an array of them (`NC_CHAR` is one text value of any
length). As in HDF5's convention ([hdf5.md §2.1](../hdf5/spec.md#21-declaration-and-attributes)), the
attributes are the node's own, beside `refkv_zarrified`, because they are the netCDF attributes
xarray reads.

**`_FillValue`.** A variable's `_FillValue` is in the form xarray's Zarr backend decodes for the
array's data type, as in [hdf5.md §6](../hdf5/spec.md#6-attributes): on a variable of a float type, one
number is the base64 of the 8 little-endian bytes of its value as a binary64; on a variable of an
integer type, one integer is the integer, and so is one float whose value is an integer. Any other
`_FillValue` is not presented (reason `fill_value`): one of several values, a float that is not an
integer (xarray-data's `eraint_uvz.nc` gives `int16` variables a `_FillValue` of NaN), and any on an
`NC_CHAR` variable, for which that backend decodes none. The header, in the file's bytes, still holds it,
and the array's fill value is still the `_FillValue` where it is one value of the variable's type
([§3](#3-variables)). A global attribute `_FillValue` is presented as any other.

When two attributes of a node have one name, the first is presented. An attribute named
`zarr_conventions` or `refkv_zarrified` is not presented (reason `reserved`). Each reason is in the
node's source metadata.

## 6. Source metadata

Everything else the file holds is in its bytes, which the hierarchy references at
`refkv_source/file` ([§12](#12-the-sources-bytes)).

### 6.1 The root

<a id="type-netcdf3root"></a>**`Netcdf3Root`**, the root's `netcdf3` member:

| member | value |
|---|---|
| `format` | `"classic"` (CDF-1), `"64-bit offset"` (CDF-2) or `"64-bit data"` (CDF-5) |
| `version` | the version byte, 1, 2 or 5 |
| `numrecs` | the header's record count, or `"streaming"` for the all-ones value ([§7.3](#73-records)) |
| `records` | the record count the arrays use ([§7.3](#73-records)) |
| `recsize` | the bytes from a record's start to the next's |
| `header` | the bytes of the header ([§7.2](#72-reading)) |
| `dimensions` | each dimension's `{"name", "length"}`, in order, with `"unlimited": true` for one of length 0; the name a text value |
| `attributes` | each global attribute's `{"type", "count"}` (its type's name of [§3.1](#31-data-types), `NC_BYTE` and so on, and its count of values), by name |
| `unpresented_attributes` | when some are not presented: each one's reason, by name |
| `unpresented` | when some variables are not presented: `[{"name", "index", "reason"}]` in the header's order, the name a text value and `index` the variable's position in the header |

### 6.2 Variables

<a id="type-netcdf3variable"></a>**`Netcdf3Variable`**, a variable's array's `netcdf3` member: `index`, its position in the header's
variable list, from 0; `type`, its type's name; `record`, `true` for a record variable; `begin`, the
header's offset of its data; `vsize`, the header's `vsize`; and `attributes` and
`unpresented_attributes` as the root's.

### 6.5 What the layout does not express

This section is informative.

- **Strings.** An `NC_CHAR` variable is presented as characters, not as strings of its last axis,
  as HDF4's text datasets are ([hdf4.md §3.3](../hdf4/spec.md#33-text)): netCDF3 has no string type, and
  which axis holds a string's characters is a convention of readers (xarray's `_Encoding` and
  `char_dim_name`), not of the file.
- **Masked characters.** xarray's netCDF backend masks an `NC_CHAR` variable's values equal to its
  `_FillValue`; its Zarr backend decodes no `_FillValue` on such an array, so the zarrified
  variable reads unmasked ([§5](#5-attributes)).
- **The record count's growth.** The arrays hold the records the file has when it is zarrified.
- **Many small record chunks.** A record variable of rank 1, such as a time coordinate, is one
  chunk per value. A virtual shard ([zarrify §2.1](../../spec/zarrify.md#21-virtual-shards)) would hold
  them in fewer keys; this version keeps a chunk one range of the file, as VirtualiZarr's manifests
  need.
- **The header's reserved space** (netCDF-C's `h_minfree` and `v_align`), which is in the file's
  bytes only.

# Part 2. The profile

The netCDF3 profile of [spec/zarrify.md](../../spec/zarrify.md) is [§7](#7-netcdf3-profile) of this
document. What every profile's Part 2 shares is in
[spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles).

## 7. netCDF3 profile

**Signature** ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input), tested at the precedence of
[formats/netcdf3/profile.json](../../formats/netcdf3/profile.json)): bytes 0–3 of `H` are `C`, `D`, `F` and the version
byte 1, 2 or 5.

### 7.1 Choosing the profile

The signature chooses the profile; no other profile reads a netCDF3 file. A netCDF4 file is an HDF5
file, which the HDF5 profile reads.

### 7.2 Reading

The header is, in the format specification's grammar, every number big-endian:

```
header    = magic numrecs dim_list gatt_list var_list
magic     = 'C' 'D' 'F' version            (version 1, 2 or 5)
dim_list  = ABSENT | NC_DIMENSION nelems [dim ...]
gatt_list = att_list
att_list  = ABSENT | NC_ATTRIBUTE nelems [attr ...]
var_list  = ABSENT | NC_VARIABLE nelems [var ...]
ABSENT    = ZERO nelems                    (both 0)
dim       = name dim_length
attr      = name nc_type nelems [values]   (padded to 4 bytes)
var       = name nelems [dimid ...] att_list nc_type vsize begin
name      = nelems namestring              (padded to 4 bytes)
```

The tags (`NC_DIMENSION` 10, `NC_VARIABLE` 11, `NC_ATTRIBUTE` 12, `ZERO`) and `nc_type` are 4
bytes. `numrecs`, `nelems`, `dim_length`, `dimid` and `vsize` are 4 bytes in CDF-1 and CDF-2 and 8
bytes in CDF-5; `begin` is 4 bytes in CDF-1 and 8 bytes in CDF-2 and CDF-5. Each is read unsigned.
Names, and attribute values, are padded with bytes to a multiple of 4. The header ends at the end of
the variable list. A name is its bytes to the first NUL byte, as netCDF-C reads it: the format
specification counts no NUL in `nelems`, but netCDF-C's own test file `ref_nctest_classic.nc` names
a variable `yy` in three bytes, `yy` and a NUL.

The profile reads in rounds: the first `min(2^16, size)` bytes, and then, while the header runs past
what was read, a prefix at least twice as long and at least as long as the structure that ran past
needs, to the file's end at most. It reads nothing else: the data
of a variable is never read, but for the edge chunks a projection copies
([§7.5](#75-chunk-references)).

The bytes of one record's values of a variable are its **slice** `s`: the element size of its type
times the lengths of its dimensions after the first. A variable's bytes are its element size times
its dimensions' lengths (a record variable's first counted as 1, for its slice); its **padded size**
is that rounded up to a multiple of 4. netCDF-C computes these itself (`NC_var_shape`), and so does
the profile: the header's `vsize` is recorded ([§6.2](#62-variables)), not used, since a writer
caps it at 2^32 − 1 for a variable of 4 GiB or more.

### 7.3 Records

The **record size** `recsize` is the sum of the record variables' padded sizes, but for a file of
one record variable, whose records are its slices one after another, unpadded (netCDF-C's
`NC_computeshapes`). The records start at `begin_rec`, the least `begin` of a record variable: the
record `r` of a record variable whose `begin` is `b` is the slice at `b + r × recsize`.

The **record count** is `numrecs`, unless `numrecs` is all ones (4 or 8 bytes of `0xFF`), which a
writer that streams the file leaves there: it is then `floor((F − begin_rec) / recsize)`, `F` the
file's size, as netCDF-C reads it (`NC_STREAMING`), and 0 for a file with no record variable.

### 7.4 Checks

A zarrifier MUST reject the input, with these messages, in this order:

- **Magic:** a file of fewer than 4 bytes, or not starting with `CDF` and the version byte 1, 2 or 5
  (`not a netCDF3 file`).
- **The header:** a header that runs past the file (`the header runs past the end of the file`), or
  past 2^26 bytes, the budget `netcdf3.header_bytes`, which a caller raises
  ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)) (`budget: the header is more than
  67108864 bytes (limit "netcdf3.header_bytes")`); a list whose tag and count are
  neither its own tag nor both 0 (`the <list> has the tag <t> and <n> elements`, `<list>` the
  dimension list, the global attribute list, the variable list, or the attribute list of variable
  `<k>`); an attribute's type not among [§3.1](#31-data-types)'s (`the attribute <a> has the unknown
  type <t>`), or one of CDF-5 alone in a CDF-1 or CDF-2 file (`the attribute <a> has the type <t>,
  of CDF-5 only`); a variable's likewise (`variable <k> has the unknown type <t>`, `variable <k> has
  the type <t>, of CDF-5 only`); a variable's dimension that is not one of the file's (`variable <k>
  names the dimension <d>, of <n>`); a dimension of length 0 after a variable's first (`variable
  <k> has the unlimited dimension at axis <a>`). `<k>` is the variable's position in the header,
  and `<a>` the attribute's name as text.
- **The data**, of the variables in the header's order within each check: a variable of more than
  2^64 bytes (`variable <k> holds more than 2^64 bytes`); a fixed-size variable whose bytes run past
  the file (`variable <k> (<n> bytes at byte <o>) runs past the end of the file`) or begin inside
  the header (`variable <k> begins at byte <o>, inside the header of <h> bytes`); a record variable
  that begins inside the header, with the same message; two record variables whose slices overlap in
  a record, or one whose slice runs past the record's end (`the slices of record variable <k>
  overlap the next`, `<k>` the one of the lesser offset in the record); records that run past the
  file (`record <r> of variable <k> runs past the end of the file`, of the last record, the first of
  the variables whose slice runs past); and two fixed-size variables, or one and the records, whose
  bytes overlap (`variables <j> and <k> overlap`, `variable <k> and the records overlap`), the first
  such pair in the order of their first bytes.

netCDF-C reads some of these files: it reads bytes past the file's end as zeros, so a truncated
header or truncated data opens, and it reads the types of CDF-5 in a CDF-1 or CDF-2 file. The
profile rejects them, as scipy and VirtualiZarr do: no chunk can reference bytes the file does not
hold, and the format specification gives CDF-1 and CDF-2 six types.

No attribute, name or variable that the profile does not present rejects the input: the source
metadata records it ([§6.1](#61-the-root)).

### 7.5 Chunk references

<a id="type-netcdf3chunk"></a>**`Netcdf3Chunk`**, a chunk of a variable's array: one range of source
0, as [§3.2](#32-chunks) cuts it, but for an edge chunk of a fixed-size variable's contiguous cut,
which is the range and its zero padding, a range of the zero data source
([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), or, where that reference would pass the payload
limit, the chunk's bytes, copied ([§11](#11-source-values-as-arrays)).

### 7.6 Summary

Both implementations print `format`, `dimensions`, `variables` (the arrays presented),
`unpresented` (a count by reason), `records`, `header` (its bytes), `chunk_entries` (the chunks
written) and `rounds`.

### 7.7 The description

This section is not part of the convention: nothing it specifies is written in an output. The
parser returns, beside the IR, a **description** of the file: what it found of the source, for a
projection to read with the IR and its stored arrays
([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)). It holds none of an output's
decisions: which variables are nodes and why the others are not ([§2](#2-the-hierarchy)), the
attributes presented and their forms ([§5](#5-attributes)), and the arrays' Zarr data types, fill
values, codecs, dimension names and chunks ([§3](#3-variables)) are the projection's. It is a JSON
object with these members:

| member | value |
|---|---|
| `version` | the version byte, 1, 2 or 5 |
| `numrecs` | the header's record count, or null for the all-ones value ([§7.3](#73-records)) |
| `records` | the record count ([§7.3](#73-records)) |
| `recsize` | the record size ([§7.3](#73-records)) |
| `header` | the bytes of the header ([§7.2](#72-reading)) |
| `dimensions` | each dimension, in the header's order: `name`, a text value ([§10](#10-source-metadata-as-json)), and `length`, 0 for the unlimited one |
| `attributes` | the global attributes, in the header's order, each as below |
| `variables` | each variable, in the header's order, each as below |
| `elements` | the ids of IR elements ([formats/netcdf3/source-model.md](source-model.md)) by name: `header`, which keys the variables' stored arrays ([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)) |

An attribute has these members:

| member | value |
|---|---|
| `name` | its name, a text value |
| `type` | its type's name ([§3.1](#31-data-types)), `NC_BYTE` and so on |
| `count` | its count of values, `nelems` |
| `value` | its values as JSON ([§5](#5-attributes)'s table): one value alone, none or several an array, `NC_CHAR` one text value without its trailing NUL bytes |
| `data` | an attribute of one value only: its bytes, big-endian, in hexadecimal |

and a variable these:

| member | value |
|---|---|
| `name` | its name, a text value: a string where it is UTF-8 |
| `dimensions` | the ids of its axes' dimensions, positions in `dimensions` |
| `type` | its type's name |
| `record` | `true` for a record variable |
| `shape` | its dimensions' lengths, a record variable's first the record count |
| `begin`, `vsize` | the header's `begin` and `vsize` |
| `attributes` | its attributes, each as above |

The variable at position `k` of `variables` is the stored array of index `k` keyed by the `header`
element. The projection reads a node's name from a variable's `name`, its data type and default
fill value from its `type` ([§3.1](#31-data-types)), its fill value and `_FillValue`'s form from
the `data` of its first `_FillValue` ([§3](#3-variables), [§5](#5-attributes)), its chunks from its
`shape`, `begin`, `type` and the file's `recsize` ([§3.2](#32-chunks)), and the source metadata
of [§6](#6-source-metadata) from the description as it is.

# Part 3. The convention's general rules

These sections are the convention's ([Part 1](#part-1-the-convention)), which follows them; they
come after the profile so that the format's own rules come first.

## 8. Attributes

**Which nodes.** The root node of the hierarchy (the document `zarr.json`) always declares the
convention, in an output refkv's profile writes. In an output a plugin wrote
([spec/layout.md](../../spec/layout.md)) the root is the plugin's, and a declaration a node of it holds,
one kept from the base among them, is the plugin's claim, which refkv neither checks nor vouches
for. Any other node declares it when, and only when, the node has source metadata (below): in this
convention, every variable's array ([§1](#1-declaration)). A node that declares it has, in its
attributes, the members of a <a id="type-declaration"></a>**`Declaration`**:

| member | type | presence | value |
|---|---|---|---|
| `zarr_conventions` | array of [`ConventionMetadata`](#type-conventionmetadata) | required | `[C]`, `C` the convention's CMO ([§1](#1-declaration)) |
| `refkv_zarrified` | [`RootProperty`](#type-rootproperty) or [`NodeProperty`](#type-nodeproperty) | required | the property (below): a `RootProperty` on the root, a `NodeProperty` on a variable's array |

**The property.** On the root, `refkv_zarrified` is the object

```json
{"profile": "netcdf3", "version": N, "source": {"url": "<U>", "size": Z}, "netcdf3": S}
```

and on any other node `{"netcdf3": S}`. `N` is the convention's version, and `S` is the node's
**source metadata**, an object whose content [§6](#6-source-metadata) specifies: what the file's
header holds for that node, translated by [§10](#10-source-metadata-as-json).

<a id="type-rootproperty"></a>**`RootProperty`**, the root's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `profile` | string | required | `"netcdf3"` |
| `version` | integer | required | `N`, the convention's version |
| `source` | [`Source`](#type-source) | required | the source |
| `"netcdf3"` | [`Netcdf3Root`](#type-netcdf3root) | required | `S`, the root's source metadata ([§6.1](#61-the-root)) |

<a id="type-nodeproperty"></a>**`NodeProperty`**, a variable's array's `refkv_zarrified`:

| member | type | presence | value |
|---|---|---|---|
| `"netcdf3"` | [`Netcdf3Variable`](#type-netcdf3variable) | required | `S`, the variable's source metadata ([§6.2](#62-variables)) |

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
source's metadata that grows with the data and the source's values kept as arrays
([§11](#11-source-values-as-arrays)). This convention keeps neither, so the node's `zarr.json`,
which exists only when it has source metadata or arrays, does not exist. The references to the
source's bytes are under it, as keys that are not nodes ([§12](#12-the-sources-bytes)).

**Nothing else.** Outside `refkv_zarrified`, a node's attributes hold only members that the
hierarchy's target formats define, where the convention places them:

| member | defined by | on |
|---|---|---|
| `zarr_conventions` | [`Declaration`](#type-declaration) | the nodes that declare the convention |

Everything taken from the source goes under the key, on the node it belongs to, so it can neither
collide with nor masquerade as the target formats' metadata. This convention departs from this, as
HDF5's does: a node's attributes are also the file's netCDF attributes, beside the key
([§5](#5-attributes)), because they are the attributes xarray reads.

## 9. Arrays

Every variable's array's `zarr.json` is the JSON object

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

with no other members, and the values [§3](#3-variables) gives. Chunk keys are
`<array path>/c/<i0>/<i1>/...` (`<array path>/c` for an array of rank 0). A chunk whose data the
file does not contain has no entry (it reads as the fill value).

<a id="type-arraydocument"></a>**`ArrayDocument`**, an array's `zarr.json`:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"array"` |
| `shape` | array of integer | required | the array's size along each axis ([§3](#3-variables)) |
| `data_type` | string or object | required | a Zarr v3 data type, by the variable's type ([§3.1](#31-data-types)) |
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": [...]}}`, one chunk size per axis ([§3.2](#32-chunks)) |
| `chunk_key_encoding` | object | required | `{"name": "default", "configuration": {"separator": "/"}}` |
| `fill_value` | number or string | required | the variable's `_FillValue`, or its type's default fill value ([§3](#3-variables)), not always `0` |
| `codecs` | array of object | required | the codecs below |
| `dimension_names` | array of string | required | the names of the variable's dimensions, in order ([§4](#4-dimensions)) |
| `attributes` | object | required | a [`Declaration`](#type-declaration) with the variable's source metadata ([§8](#8-attributes)), and the variable's attributes ([§5](#5-attributes)) |

<a id="type-groupdocument"></a>**`GroupDocument`**, a group's `zarr.json`, the root's:

| member | type | presence | value |
|---|---|---|---|
| `zarr_format` | integer | required | `3` |
| `node_type` | string | required | `"group"` |
| `attributes` | object | required | a [`Declaration`](#type-declaration) ([§8](#8-attributes)), and the file's global attributes ([§5](#5-attributes)) |

**Codecs.** `codecs` is one codec, `{"name": "bytes"}` (no `configuration`) for a 1-byte data type,
and `{"name": "bytes", "configuration": {"endian": "big"}}` for a larger one.

**Codec names.** Every codec this convention names is one that a reader of Zarr v3 finds by its
name:

| codec | whose name | its Python package | specified in |
|---|---|---|---|
| `bytes` | zarr-python | zarr-python |  |

## 10. Source metadata as JSON

[§6](#6-source-metadata) lists, for each node, the file's fields and how each becomes a member of
`S`. Unless it says otherwise:

- **Names.** A field's member is named as the format specification names the field, and members
  appear in the order the section lists them. A field the source does not have is absent (not
  `null`). The order of an object's members is not significant: producers compare JSON values
  ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)), and a JavaScript producer
  cannot keep integer-like names in place.
- **Values** become JSON by their kind, as the table says; this document names these types in its
  own tables:

  | kind of value | type | JSON |
  |---|---|---|
  | an integer | <a id="type-integer"></a>`Integer` | a JSON integer (an optional `-` and decimal digits, without a fraction or an exponent) of its exact value, whatever its magnitude |
  | a text field | <a id="type-text"></a>`Text` | a **text value**: a string, or the object `{"latin1": T}` (below) |
  | a name taken from the source (an attribute's name) | <a id="type-name"></a>`Name` | a string, read as a text value is but without the tag: UTF-8 if valid, else ISO 8859-1 |
  | an array of values | `array of T` | an array, in order |

- **Text values.** A fixed-size character field's text is its bytes up to the first NUL (all of
  them if there is none). If the bytes are valid UTF-8, the text value is the JSON string they
  encode. Otherwise it is the object `{"latin1": T}`, where `T` is the string in which each byte
  `b` is the code point U+00`bb` (ISO 8859-1, not windows-1252, which some decoders give for that
  label). The tag keeps two byte strings that would read alike apart (`C3 A9` is `"é"`, `E9` is
  `{"latin1": "é"}`), so the bytes can always be recovered.
- **Names from the source.** When two names of one object read alike, the first, in the order the
  convention gives, is kept and the others are left out (their values are not read).

Producers compare these as JSON values: numbers by their values (an integer exactly, every digit),
strings by their characters ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).

An `Integer` past 2^53 − 1 in magnitude has more digits than a binary64 value holds, so a consumer
that needs its exact value parses integers as big integers. In JavaScript, `JSON.parse` with a
reviver that turns into a `BigInt` only a number whose source text (`context.source`) matches
`^-?(0|[1-9][0-9]*)$` and that lies outside −(2^53 − 1) to 2^53 − 1 (any other number, one with a
fraction or an exponent among them, stays a binary64); an engine whose `JSON.parse` gives a reviver
no source text needs a lossless JSON parser instead. Python's `json` module reads every integer
exactly. An integer of the source's binary fields is within its field's width.

## 11. Source values as arrays

This convention keeps none of the source's values as arrays of the source metadata node. A
fixed-size variable's data ([§3.2](#32-chunks)) is cut as **contiguous values**, by the rule below,
with the chunk limit 2^20 bytes.

<a id="type-contiguous"></a>**Contiguous values** (an array of shape `S`, of rank `r`, whose elements of `e` bytes the source
holds contiguously in row-major order) are cut so that no chunk holds more than the chunk limit and
none lies outside the array. With `s_j = e × S[j+1] × … × S[r−1]`, the bytes of one index along
axis `j`, and `L` the chunk limit, an axis `j` with `s_j ≤ L` and `n = S[j]` is cut into
`k = ceil(n / floor(L / s_j))` chunks, or rather, among the counts `q = k`, …, `min(2k, n)` (each
with chunks of `c = ceil(n / q)` indices and the edge padding `(ceil(n / c) × c − n) × s_j` bytes),
the first whose padding is at most 1024 bytes, or, if none is, the one with the least padding (the
first of equals), when that padding is at most 64512 bytes (2^16 − 2^10) and, times the number of
edge chunks (`S[0] × … × S[j−1]`), at most 2^20 bytes or 1/64 of the array's bytes
(`floor(e × S[0] × … × S[r−1] / 64)`), whichever is larger. The cut axis `a` is the first `j` with
`s_j ≤ L` (`e` is at most `L`) that some such count fits, or the last axis, with `k` chunks, if none
does. The chunk shape is 1 along the axes before `a`, `c` along `a` and `S[j]` along those after,
and the grid has `ceil(n / c)` chunks along `a`. The chunk at `(i_0, …, i_{a−1}, q, 0, …, 0)` is the
`m × s_a` bytes, `m = min(c, n − q × c)`, that start
`((… (i_0 × S[1] + i_1) × … ) × S[a−1] + i_{a−1}) × n × s_a + q × c × s_a` bytes into the values;
when `m < c` it is padded with `(c − m) × s_a` zero bytes, a literal of the reference when the
reference fits in a payload ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)), and otherwise the
chunk is copied with its padding. (A profile may name that literal's bytes as a range of its zero
data source instead, as [spec/zarrify.md §1.2](../../spec/zarrify.md#12-input) allows: the chunk is copied
all the same when the reference, with the literal, would not fit.) An array of rank 0 is one chunk;
an array with a size of 0 has no chunks, and the chunk shape `max(1, S[j])`.

What each chunk holds is these bytes. A producer references them in the source where it can, and
copies them where it must.

## 12. The source's bytes

The hierarchy references the bytes it was made from, under `refkv_source`, and records nothing of
how a producer read them: no structure of the source beyond what the convention presents. A reader
that wants a value the hierarchy does not present reads it from those bytes, by the format
specification. A netCDF3 source is a file ([spec/zarrify.md §1.2](../../spec/zarrify.md#12-input)): the
entry `refkv_source/file` is a reference whose single range is `(0, 0, Z)`, the whole file, `Z` its
size, and the root's [`Source`](#type-source) has the member `size`, `Z`. There is no such entry
when `Z` is 0.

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
below it would reject the input; this convention presents none there, since a variable named
`refkv_source` is not presented ([§2](#2-the-hierarchy)).
