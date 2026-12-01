# Zarr v2's source model

The elements of a Zarr v2 source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/zarr2/schema.json`.

## Elements

The IR is a store IR ([design/IR.md §4](../../design/IR.md#4-store-irs)). Paths are relative to the IR's
root, whose path is `""`; `<d>`, `<k>` are a directory's and an object's key segments, named by
[design/IR.md §4](../../design/IR.md#4-store-irs) (so a chunk key's trailing digits are its name index).
Types are those of [design/IR.md §3](../../design/IR.md#3-types).

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the store's root directory (no extent) |
| `…/<d>` | struct | | a directory of the store (no extent) |
| `…/<k>` | object | | an object of the store: `(0, s)`, `s` its listed size. It is **held** when it is a document [formats/zarr2/spec.md §2](../../formats/zarr2/spec.md#2-nodes) reads (the `.zgroup` of an explicit group, the `.zarray` of an array, the `.zattrs` of either), and otherwise **referenced** (a chunk object, an other object of [formats/zarr2/spec.md §5](../../formats/zarr2/spec.md#5-other-objects)) or empty |
| `…/<k>/<m>` | value | `ascii[n]` | in a held object: the text of the value of its top-level member `m`, as written (`n` its bytes); the members' keys are named as [design/IR.md §1](../../design/IR.md#1-elements) names source texts (a key that is empty, holds `/` or `~`, is `gaps` or `json`, or repeats an earlier one is escaped and indexed, as ND2's names are, [ND2's source model](../nd2/source-model.md#elements), so that no member takes the gaps' name or the whole document's) |
| `…/<k>/json` | value | `ascii[s]` | in a held object of more than 4096 top-level members: the whole document, in place of a value per member |
| `…/<k>/gaps/<offset>` | gap | | in a held object: the bytes between its members' values (the braces, the keys, the colons, commas and whitespace), or the whole object when it has no member |

The IR lists every object of the store, documents nested under arrays, `.zmetadata` and empty
objects included, with its size.
