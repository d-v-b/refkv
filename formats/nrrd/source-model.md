# NRRD's source model

The elements of a NRRD source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/nrrd/schema.json`.

## The store IR

The IR is a **store IR** ([design/IR.md §4](../../design/IR.md#4-store-irs)) whose objects are the files the
profile read. Its leaves partition each object. A file the chunks reference is **described in
place**: its bytes stay in the file, which is a source of the archive
([formats/nrrd/spec.md §8.5](../../formats/nrrd/spec.md#85-chunks)), and the IR holds none of them.
A file no chunk references is **held**: the IR holds its bytes, as a store's documents are held
([design/IR.md §4](../../design/IR.md#4-store-irs)).

| object | key | in the IR |
|---|---|---|
| an attached header's file, which holds the data | its key | described in place |
| a detached header's file | its key | held |
| a detached header's data file | its key below the header's directory ([formats/nrrd/spec.md §8.3](../../formats/nrrd/spec.md#83-the-data-file)) | described in place |

## Elements

Paths are relative to the IR's root ([design/IR.md §1](../../design/IR.md#1-elements)), whose children are
the objects and directories; the paths below are relative to each object. Types are those of
[design/IR.md §3](../../design/IR.md#3-types).

| path | kind | type | extent: what |
|---|---|---|---|
| `lines/<i>` | value | `ascii[k]` | in the header file: line `i` of the header, its line end included (`k` bytes): the magic first, the blank line last when one ends the header |
| `data` | data | | in the data's file (the header file for an attached header, the data file for a detached one): `(D, B)` for the raw encoding, `(D, size − D)`, the stream to the file's end, for the gzip and bzip2 encodings ([formats/nrrd/spec.md §8.4](../../formats/nrrd/spec.md#84-the-data)); its form `{"geometry": {"type": T, "shape": S}, "codec": {"encoding": E, "endian": e}, "recipe": [["src", 0, null]]}`, `T` the `type` field's descriptor, trimmed, in lower case (a name of [formats/nrrd/spec.md §3](../../formats/nrrd/spec.md#3-data-types-and-encodings)'s table, not a Zarr data type, which is the projection's, [design/IR.md §2](../../design/IR.md#2-forms-and-recipes)), `S` the shape of `V` ([formats/nrrd/spec.md §4.1](../../formats/nrrd/spec.md#41-the-array)) and `endian` present when the header has an `endian` field |
| `gaps/<offset>` | gap | | bytes no other element claims: the lines and bytes line skip and byte skip pass over, the bytes after the data, and a detached header's bytes after its blank line |

The elements are determined by the files.
