# Neuroglancer precomputed's source model

The elements of a Neuroglancer precomputed source's IR, as refkv's parser builds them: internal,
and no part of the convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/precomputed/schema.json`.

## Elements

The IR is a store IR ([design/IR.md §4](../../design/IR.md#4-store-irs)). Paths are relative to the IR's
root; the root and the directories are the listing's, so the path of an object is its key, each
segment named by [design/IR.md §4](../../design/IR.md#4-store-irs).

| path | kind | type | what |
|---|---|---|---|
| `""` | struct | | the root: the store's root directory (no extent) |
| a directory's path | struct | | each directory of the store (no extent) |
| `info` | object | | the document: held, extent `(0, s)` |
| `info/<m>` | value | `ascii[n]` | the value of the document's top-level member named `<m>`, its bytes as written: the member's JSON text, named by the rule of [N5's source model](../n5/source-model.md#elements) |
| `info/gaps/<o>` | gap | | the rest of the document at offset `<o>`: braces, member names, colons, commas and whitespace |
| `info/json` | value | `ascii[s]` | in place of the members and gaps, the whole document, when it has more than 4096 top-level members |
| any other key | object | | every other object: referenced (one leaf, its whole source) when its size is not 0, empty otherwise |
