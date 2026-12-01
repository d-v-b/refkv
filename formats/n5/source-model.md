# N5's source model

The elements of an N5 source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/n5/schema.json`.

## The store IR

The IR is a store IR ([design/IR.md §4](../../design/IR.md#4-store-irs)) of the container, with its objects'
keys and sizes. The recorded ignored keys of
[spec/zarrify.md §1.4](../../spec/zarrify.md#14-store-inputs) are not objects, so the IR does not
hold them. The IR's elements (the N5 **source model**) are below: the documents the profile reads
are held, and every other object (blocks, other objects, documents it does not read) is
referenced, or empty.

## Elements

Paths are relative to the IR's root, whose path is `""`; the root and the directories are the
listing's ([design/IR.md §4](../../design/IR.md#4-store-irs)), so the path of an object is its key, each
segment named by that section's rule. `<D>` is a node's path (`""` for the root), `<m>` a member's
name and `<o>` a decimal name index.

| path | kind | type | what |
|---|---|---|---|
| `""` | struct | | the root: the store's root directory (no extent) |
| a directory's path | struct | | each directory of the store (no extent) |
| `<D>/attributes.json` | object | | the document of a node (an explicit group or a dataset, [formats/n5/spec.md §2](../../formats/n5/spec.md#2-nodes)): held, extent `(0, s)` |
| `<D>/attributes.json/<m>` | value | `ascii[n]` | the value of the document's top-level member named `<m>` (below), its bytes as written: the member's JSON text |
| `<D>/attributes.json/gaps/<o>` | gap | | the rest of the document at offset `<o>`: braces, member names, colons, commas and whitespace (the whole document when it has no member) |
| `<D>/attributes.json/json` | value | `ascii[s]` | in place of the members and gaps, the whole document, when it has more than 4096 top-level members |
| any other key | object | | every other object: a block, an other object ([formats/n5/spec.md §6](../../formats/n5/spec.md#6-other-objects)), a candidate's document that is not read ([formats/n5/spec.md §2](../../formats/n5/spec.md#2-nodes)); referenced (one leaf, its whole source) when its size is not 0, empty otherwise |

**Members.** A document's top-level members are its values' elements in the order the document
writes them, a member written twice being two elements (the hierarchy reads the last,
[spec/zarrify.md §1.6](../../spec/zarrify.md#16-json-documents)). They are named by the rule of
[ND2's source model](../nd2/source-model.md#elements), with `gaps` and `json` the fixed names: among the members, in order,
one whose name `t` is not empty, holds no `/` or `~`, is neither `gaps` nor `json` and is the first
with name `t` is named `t`, with no name index; any other is named `t` with `%`, `/` and `~`
percent-encoded, then `~`, with the number of earlier members named `t` as its name index. A name
read from an escape that leaves a surrogate unpaired has U+FFFD in place of that surrogate (the
bytes of the document keep the escape).
