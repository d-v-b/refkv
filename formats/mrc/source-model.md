# MRC's source model

The elements of an MRC source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/mrc/schema.json`.

The IR's elements leave nothing out: the header, the extended header, the data, and every byte
after them.

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)). Types are those of
[design/IR.md §3](../../design/IR.md#3-types), with `E` the file's byte order
(`<` little, `>` big) and `n` the extended header's length (`nsymbt`).

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, `(0, size)` |
| `header` | value | record | `(0, 1024)`: the header as one record, a field per field of [mrc §2](../../formats/mrc/spec.md#2-the-header) in its order and named as there: `Ei4` or `Ef4` for its type (`[k]` for `T[k]`), `u1[4]` for `machst`, `bytes[k]` for `bytes[k]`, `cstr[k]` for `char[k]`, and `{text:cstr[80]}[10]` for `label` |
| `extended` | value | `bytes[n]` | `(1024, n)`, when `n > 0`: the extended header, opaque |
| `data` | data | | `(1024 + n, B)`, `B` the data's size ([mrc §8.1](../../formats/mrc/spec.md#81-header)): the data; its form's geometry is `{"mode": M, "samples": 1}`, `M` the header's mode, with `"bits": 4` for mode 101 ([mrc §3](../../formats/mrc/spec.md#3-data-types)), in place of a data type (an output's data type is its projection's, [design/IR.md §2](../../design/IR.md#2-forms-and-recipes)), its codec `{"endian": "little" \| "big"}`, and its recipe `[["src", 0, null]]` |
| `gaps/<offset>` | gap | | bytes no other element claims: those after the data |

A file gzipped whole ([mrc §8.4](../../formats/mrc/spec.md#84-gzipped-files)) has one element beside the root: `data`, of extent
`(0, size)`, the gzip stream, its codec `{"encoding": "gzip", "endian": "little" \| "big", "skip":
1024 + n}`. The file's bytes do not show the header, so [`MrcRoot`](../../formats/mrc/spec.md#type-mrcroot) is all that holds it.

The extended header is opaque bytes, which a zarrifier never reads.
