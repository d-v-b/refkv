# HDF4's source model

The elements of an HDF4 source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/hdf4/schema.json`.

| path | kind | what |
|---|---|---|
| `magic` | value, `bytes[4]` | the magic number |
| `descriptors/<k>` | value | the `k`-th descriptor block of the chain, from 0: `{count:>i2,next:>u4,descriptors:{tag:>u2,ref:>u2,offset:>u4,length:>u4}[count]}` |
| `elements/<tag>/<ref>` | value or data | every element a descriptor describes with a length of at least 1: a value (`bytes[n]`; a number type `{version:u1,type:u1,width:u1,class:u1}`) when the profile reads it ([hdf4 §9.2](../../formats/hdf4/spec.md#92-reading)), else data whose form is `{"recipe": [["src", 0, null]]}` |
| `gaps/<offset>` | gap | bytes no element claims |

Two descriptors whose elements overlap are an element and an alias of it. Every byte no element
claims is a gap: the IR's leaves rebuild the file. An element the profile reads
([hdf4 §9.2](../../formats/hdf4/spec.md#92-reading)) is held in the IR as its descriptor gives it.
