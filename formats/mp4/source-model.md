# MP4's source model

The elements of an MP4 source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/mp4/schema.json`.

## Elements

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)).

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the whole file |
| `<box>` | struct | | a box: the whole box; a top-level box at the root, a child box under its parent box |
| `<box>/header` | value | `{size:>u4,type:ascii[4]}` or `{size:>u4,type:ascii[4],largesize:>u8}` | the box's header |
| `<box>/fields`, `<box>/fields_v1`, `<box>/fields_v2` | value | the box's fields ([mp4 §2](../../formats/mp4/spec.md#2-boxes)) | after the header |
| `<box>/entries` | value | the box's table ([mp4 §2](../../formats/mp4/spec.md#2-boxes)) | after the fields |
| `<box>/name` | value | `cstr[k]` | an `hdlr` box's name |
| `<box>/data` | value | `bytes[k]` | the payload of a box the convention does not parse, opaque |
| `<box>/rest` | value | `bytes[k]` | bytes of a box that are none of its fields, table or boxes |
| `samples` | struct | | the samples of the file's tracks |
| `samples/<T>` | struct | | track `T`'s samples |
| `samples/<T>/<j>` | data | | sample `j` of track `T`, `(offset, size)`, or, for a PCM track of one sample size, the samples of its table's chunk `j` together, and of a `trun` box with no table of its track fragments; its form's codec is `{"name": E}`, `E` its track's sample entry type, and its recipe `[["src", 0, null]]`: the form has no geometry, which the stored arrays give ([spec/stored-array.md §7](../../spec/stored-array.md#7-the-formats)), and does not depend on whether the track is zarrified |
| `gaps/<offset>` | gap | | bytes no other element claims: the media data in no sample, and fewer than 8 bytes after the last box |

A box is named by its type: printable ASCII as it is but for `/`, `~`, `%`
and the space, every other byte as `%XX` (so `©nam` is `%A9nam`); a second
box of one type among its siblings, or one whose name is one of a box's own
values (`header`, `fields`, `fields_v1`, `fields_v2`, `entries`, `name`, `data`, `rest`,
`gaps`), is named as [design/IR.md §1](../../design/IR.md#1-elements) names
a repeated source name (`trak~` with the index 1 for the second `trak`). A
top-level box named `samples` would be so too. The `mdat` box has its header
alone: its payload is the samples and gaps.
