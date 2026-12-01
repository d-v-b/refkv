# GRIB's source model

The elements of a GRIB source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/grib/schema.json`.

## The store IR

The source's IR is a store IR ([design/IR.md §4](../../design/IR.md#4-store-irs)): the GRIB file,
described in place, and every index file the run read
([formats/grib/spec.md §8.2](../../formats/grib/spec.md#82-finding-the-messages)), held. Every
message's sections 0 to 6, and their bytes, are in it.

## Elements

The elements, by path below the GRIB file's object (`<file>`) or an index file's (`<index>`):

| path | kind | type or form | extent |
|---|---|---|---|
| `<file>/messages/<i>` | struct | — | message `i` |
| `<file>/messages/<i>/indicator` | value | `{magic:ascii[4],reserved:bytes[2],discipline:u1,edition:u1,length:>u8}` | section 0 |
| `<file>/messages/<i>/sections/<j>` | value | `{length:>u4,number:u1,body:bytes[n − 5]}` | the message's `j`-th section after section 0, from 0, when it is a section 1 to 5 |
| `<file>/messages/<i>/sections/<j>` | value | `{length:>u4,number:u1,indicator:u1}` | a section 6 with no bitmap |
| `<file>/messages/<i>/sections/<j>/header`, `…/bitmap` | value, data | the header's type above; `{geometry: {bits}, codec: {bitmap: "msb first"}, recipe: [[src, 0, null]]}` | a section 6 with a bitmap |
| `<file>/messages/<i>/sections/<j>` | data | `{geometry: {points, values}, codec: {packing, field}, recipe: [[src, 0, null]]}` | a section 7 |
| `<file>/messages/<i>/end` | value | `ascii[4]` | section 8 |
| `<file>/gaps/<offset>` | gap | — | bytes between messages, or after the last, that are no message ([formats/grib/spec.md §8.2](../../formats/grib/spec.md#82-finding-the-messages)) |
| `<index>/text` | value | `ascii[n]` | an index file's text |
