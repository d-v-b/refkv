# ENVI's source model

The elements of an ENVI source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/envi/schema.json`.

## The store IR

The IR is a **store IR** ([design/IR.md §4](../../design/IR.md#4-store-irs)) whose objects are the two files.
Its leaves partition each object. The data file, which the chunks reference, is **described in
place**: its bytes stay in the file, which is a source of the archive
([formats/envi/spec.md §8.5](../../formats/envi/spec.md#85-chunks)). The header file, which no
chunk references, is **held**.

| object | key | in the IR |
|---|---|---|
| the header file | its key | held |
| the data file | its key ([formats/envi/spec.md §8.3](../../formats/envi/spec.md#83-the-data-file)) | described in place |

## Elements

Paths are relative to the IR's root ([design/IR.md §1](../../design/IR.md#1-elements)), whose children are
the objects; the paths below are relative to each object. Types are those of
[design/IR.md §3](../../design/IR.md#3-types).

| path | kind | type | extent: what |
|---|---|---|---|
| `lines/<i>` | value | `ascii[k]` | in the header file: line `i`, its line end included (`k` bytes), the magic first |
| `data` | data | | in the data file: `(o, B)` for a raw file, `o` the header offset; `(0, Z)`, the whole file of `Z` bytes, for a gzip file; its form `{"geometry": {"data_type": T, "shape": S}, "codec": {"interleave": I, "endian": e, "compression": "gzip", "skip": o}, "recipe": [["src", 0, null]]}`, `T` the header's `data type` code (not a Zarr data type, which is the projection's, [design/IR.md §2](../../design/IR.md#2-forms-and-recipes)), `S` the shape of `V` ([formats/envi/spec.md §4.1](../../formats/envi/spec.md#41-the-array)), `endian` present when the data type is larger than 1 byte, `compression` for a gzip file, and `skip` for a gzip file whose header offset is above 0 |
| `gaps/<offset>` | gap | | in the data file: the header offset's bytes of a raw file |

The elements are determined by the files.
