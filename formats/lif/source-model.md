# LIF's source model

The elements of a LIF source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/lif/schema.json`.

Nothing is left out: the XML header, every memory block (an image's or not, of size 0 or not) and
the tail.

## Elements

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)); `<i>` is a decimal name index.

| path | kind | type | what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, extent `(0, size)` |
| `header` | struct | | the header block |
| `header/fields` | value | `{test:<u4,length:<u4,magic:u1,characters:<u4}` | its fixed part |
| `header/xml` | value | `utf16[2c]` | the XML header, when `c > 0` |
| `versions` | value | `{magic:u1,version:<u4,magic2:u1,version2:<u4}` | a LOF's version fields ([lif §2.5](../../formats/lif/spec.md#25-leica-object-files)) |
| `blocks/<i>` | struct | | memory block `i` ([lif §2.1](../../formats/lif/spec.md#21-blocks), and a LOF's one, `i` = 0) |
| `blocks/<i>/fields` | value | `{test:<u4,length:<u4,magic:u1,size:<u4,magic2:u1,characters:<u4}` (a LIF file of version 1), or with `size:<u8` (a LIF file of version 2, a LIFEXT file); `{magic:u1,size:<u8}` (a LOF) | its fixed part |
| `blocks/<i>/id` | value | `utf16[2m]` | its ID, when `m > 0` |
| `blocks/<i>/data` | data | | an image's block's data, when `D > 0`: form `{"geometry": {"image": k}, "codec": {"endian": "little"}, "recipe": [["src", 0, null]]}` |
| `blocks/<i>/data` | value | `bytes[D]` | any other block's data, when `D > 0` |
| `description` | struct | | a LOF's XML block |
| `description/fields` | value | `{test:<u4,length:<u4,magic:u1,characters:<u4}` | its fixed part |
| `description/xml` | value | `utf16[2c]` | its XML, when `c > 0` |
| `tail` | value | `bytes[n]` | the tail, when not empty |

## LAS X projects

A LAS X project ([lif §8](../../formats/lif/spec.md#8-las-x-documents)) has a store IR
([design/IR.md §4](../../design/IR.md#4-store-irs)): a document is read whole and **held**, with one child
`xml`, of type `xml`, its whole extent. A LOF is read as
[lif §7.2](../../formats/lif/spec.md#72-reading) says, and **described in place**, its elements
(above) under its object.
