# safetensors's source model

The elements of a safetensors source's IR, as refkv's parser builds them: internal, and no part of
the convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/safetensors/schema.json`.

## The file IR

The IR's elements (the safetensors **source model**) are below; nothing is left out: the length,
the header with its padding, and every tensor's data.

Paths are relative to the IR's root, whose path is `""` ([design/IR.md §1](../../design/IR.md#1-elements)).
Types are those of [design/IR.md §3](../../design/IR.md#3-types).

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, `(0, size)` |
| `length` | value | `<u8` | `N`, `(0, 8)` |
| `header` | value | `ascii[N]` | the header, `(8, N)`, when `N > 0` |
| `tensors/<i>` | data | | the data of the header's tensor `i` (from 0, in the header's order), `(8 + N + begin, B)`, when `B > 0`; its form is its recipe alone, `{"recipe": [["src", 0, null]]}`: its type and shape are its header entry's, and an output's data type and codec are its projection's ([design/IR.md §2](../../design/IR.md#2-forms-and-recipes)) |

A parser reads them all.

## The store IR

The store form's IR ([formats/safetensors/spec.md §9](../../formats/safetensors/spec.md#9-the-store-form))
is a store IR ([design/IR.md §4](../../design/IR.md#4-store-irs)), which lists every object. A shard whose
header passes [formats/safetensors/spec.md §8.2](../../formats/safetensors/spec.md#82-checks)'s
checks is **described in place**, whether or not it is presented: its elements are the file
form's ([the file IR](#the-file-ir)), at its offsets, and its bytes stay at its URL. Which objects
the IR describes does not depend on the hierarchy. An index or configuration that is a JSON
document is **held**: its members' values are its elements
([spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents)). Every other object is
referenced.
