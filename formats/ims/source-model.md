# IMS's source model

The elements of an IMS source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/ims/schema.json`.

The IR's elements describe the HDF5 structures the
walk ([below](#the-walk)) reads; every other byte of the file (free space,
unused allocations, the padding of blocks and heaps, the data of datasets
the walk does not reach, and structures outside the subset the profile
reads) is a gap. Nothing is left out: the IR's leaves rebuild every byte, and so
every group, dataset, attribute, link and named datatype of the file.

## Elements

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)); `<i>`, `<k>`, `<j>`, `<n>` are decimal
name indexes. Integers are little-endian, as HDF5 writes them. A value
whose type is not given is `bytes[n]`.

| path | kind | type | what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, extent `(0, size)` |
| `superblock` | value | record | the superblock ([ims §7.1](../../formats/ims/spec.md#71-hdf5-structures)): versions 2 and 3, its 48 bytes `{signature:bytes[8],version:u1,offset_size:u1,length_size:u1,flags:u1,base:<u8,extension:<u8,eof:<u8,root:<u8,checksum:<u4}`; versions 0 and 1, its 96 or 100 bytes, the root group's symbol table entry included |
| `superblock_extension` | struct | | the superblock extension's object header, as an object's `prefix`, `checksum`, `messages` and `blocks` below |
| `objects/<i>` | struct | | object `i` of the walk ([below](#the-walk)): a group, a dataset or a named datatype |
| `objects/<i>/prefix` | value | record | the object header's prefix ([ims §7.2](../../formats/ims/spec.md#72-object-headers)): version 1, `{version:u1,reserved:u1,messages:<u2,references:<u4,size:<u4,padding:bytes[4]}`; version 2, `{signature:ascii[4],version:u1,flags:u1}` with `times:<u4[4]` and `phase:<u2[2]` when its flags hold them and `size`, the first block's size (`u1`, `<u2`, `<u4` or `<u8`) |
| `objects/<i>/checksum` | value | `<u4` | version 2: the checksum after the first block |
| `objects/<i>/blocks/<j>` | struct | | version 2: continuation block `j` (from 1): its `signature` (`ascii[4]`, `OCHK`) and `checksum` (`<u4`) |
| `objects/<i>/messages/<k>` | struct | | message `k` of the header, in block order, continuation and null messages included |
| `…/messages/<k>/header` | value | record | version 1, `{type:<u2,size:<u2,flags:u1,reserved:bytes[3]}`; version 2, `{type:u1,size:<u2,flags:u1}` (with `order:<u2` when the header tracks creation order) |
| `…/messages/<k>/data` | value or struct | | the message's data; an attribute message (type 0x0C, not shared) is the struct of an **attribute** (below), a link message (0x06) the struct of a **link** |
| `objects/<i>/symbol_table` | struct | | an old-style group's links ([ims §7.3](../../formats/ims/spec.md#73-groups-and-links)): `heap` (its `header`, `{signature:ascii[4],version:u1,reserved:bytes[3],data_size:<u8,free_list:<u8,data:<u8}`, and `data`, the data segment), `nodes/<k>` (each version 1 B-tree node's `header`, `{signature:ascii[4],type:u1,level:u1,entries:<u2,left:<u8,right:<u8}`, and `entries`, its keys and children) and `snods/<k>` (each symbol table node's `header`, `{signature:ascii[4],version:u1,reserved:u1,entries:<u2}`, and `entries`, `{name:<u8,header:<u8,cache_type:<u4,reserved:<u4,scratch:bytes[16]}[e]`) |
| `objects/<i>/links` | struct | | a dense group's links ([ims §7.4](../../formats/ims/spec.md#74-version-2-b-trees-and-fractal-heaps)): `heap` (the fractal heap), `index` (the version 2 B-tree of names) and `items/<j>`, the link of the index's record `j` (a **link**) |
| `objects/<i>/attributes` | struct | | dense attributes ([ims §7.6](../../formats/ims/spec.md#76-attributes)): `heap`, `index` and `items/<j>`, the attribute of the index's record `j` (an **attribute**) |
| `…/heap` | struct | | a fractal heap: its `header` (146 bytes, a record of its fields), `blocks/<k>` (the indirect blocks the walk reads, whole, and the direct blocks' headers, in address order; the objects of a direct block are the items that name them) and `huge_index` (the version 2 B-tree of huge objects, when one was read) |
| `…/index`, `…/huge_index` | struct | | a version 2 B-tree: its `header` (`{signature:ascii[4],version:u1,type:u1,node_size:<u4,record_size:<u2,depth:<u2,split:u1,merge:u1,root:<u8,root_records:<u2,records:<u8,checksum:<u4}`) and `nodes/<k>`, each node's records, child pointers and checksum |
| `objects/<i>/index` | struct | | a chunked dataset's chunk index ([ims §7.5](../../formats/ims/spec.md#75-datasets-and-chunks)): its structures by kind, each in index order: `headers/<k>` (a fixed array's, extensible array's or version 2 B-tree's header), `nodes/<k>` (version 1 or 2 B-tree nodes), `index_blocks/<k>`, `super_blocks/<k>`, `data_blocks/<k>` and `pages/<k>` |
| `objects/<i>/chunks/<n>` | data | | the allocated chunk of grid index `n` (the row-major index of its grid coordinates, the last dimension fastest): form geometry `{"chunk": [...], "size": s}` (the chunk shape and the datatype's size), codec `{"filters": [...]}` (the pipeline's identifiers, and `"mask"` when the chunk's filter mask is not 0), recipe the whole chunk |
| `objects/<i>/data` | data | | a contiguous dataset's allocated data: form geometry `{"shape": [...], "size": s}`, codec `{"filters": []}`, recipe the whole range; or, for a dataset with an implicit chunk index that is not one of the image's, its chunks as one range from the first to the end of the last: geometry `{"chunk": [...], "size": s, "grid": [...]}`, the maximum grid ([ims §7.5](../../formats/ims/spec.md#75-datasets-and-chunks)), the chunk at grid coordinates `x` being the bytes `[i × B, (i + 1) × B)` of the range, `i` the row-major index of `x` over the maximum grid and `B` the chunk's byte count (slots of the maximum grid outside the dataset's grid are allocated, unused) |
| `global_heaps/<k>` | struct | | a global heap collection that an attribute's variable-length or region reference elements name ([ims §7.9](../../formats/ims/spec.md#79-source-metadata-structures)), in address order: its `header` (`{signature:ascii[4],version:u1,reserved:bytes[3],size:<u8}`), `objects/<p>` (the `p`th object of the collection: its `header`, `{index:<u2,references:<u2,reserved:bytes[4],size:<u8}`, and `data`) and `free` (the free space's `header`) |
| `gaps/<offset>` | gap | | any byte no element claims |

An **attribute** (a message's `data`, or a dense attribute's item) is the
struct of these elements. An attribute message whose parts do not lie within it
is one value.

| element | type | what |
|---|---|---|
| `prelude` | `{version:u1,flags:u1,name_size:<u2,datatype_size:<u2,dataspace_size:<u2}`, with `encoding:u1` in version 3 | the attribute message's fields |
| `name` | `cstr[n]` | its name |
| `datatype` | | its datatype |
| `dataspace` | | its dataspace |
| `value` | by the datatype (below) | the data |

| datatype | `value`'s type |
|---|---|
| a string | `ascii[n]` |
| an integer of 1, 2, 4 or 8 bytes with no padding bits | `<uN[c]` or `<iN[c]` (or `>` for big-endian), `c` the element count (no dimension for a scalar) |
| an IEEE binary32 or binary64 float | `<fN[c]` (or `>` for big-endian), `c` as above |
| any other | `bytes[n]` |

A **link** is the struct of these elements. A link message that does not parse is
one value.

| element | type | what |
|---|---|---|
| `fields` | `{version:u1,flags:u1}` with `type:u1`, `order:<u8` and `charset:u1` when its flags hold them, then `name_size` | the link message's fields |
| `name` | `cstr[n]` | its name |
| `target` | `<u8` | a hard link's object header address |
| `target` | `{size:<u2,path:ascii[m]}` | a soft link's path |
| `target` | `{size:<u2,value:bytes[m]}` | another type's value |

A structure two elements claim (bytes two objects share, or that a
structure overlaps) is described once; the other is an alias
([design/IR.md §1](../../design/IR.md#1-elements)). An image chunk that is an
alias is referenced all the same (the repeats of
[the references' budget](../../spec/zarrify.md#12-input) bound the amplification).

## The walk

The **walk** reads the objects that hard links reach from the root group,
by level, and never rejects the input (past a budget it refuses it, below): an object whose header cannot be read
([ims §7.2](../../formats/ims/spec.md#72-object-headers)) is an empty `objects/<i>`, and a
structure that cannot be read (its links, its attributes, its dataset
messages, its chunk index or a global heap collection) is not described.

- **Level 0** is the root group and every object the layout opens
  ([ims §2](../../formats/ims/spec.md#2-the-source)–[ims §3](../../formats/ims/spec.md#3-metadata): `DataSet`, the levels, time points and
  channels, the `Data` datasets, `DataSetInfo` and its groups, a channel's
  `ColorTable` dataset, and the groups a soft link's path opens).
- **Level `d + 1`** is the objects that the hard links of level `d`'s groups
  lead to and that no earlier level holds, in ascending address order. The
  walk refuses the input past `100,000 + 5 × N` objects in all, `N` the number
  of `Data` datasets ([ims §2.2](../../formats/ims/spec.md#22-the-imaris-layout)), the budget `ims.max_objects`,
  and past level 64 when the next level has objects, the budget `ims.walk_depth`
  ([ims §7.7](../../formats/ims/spec.md#77-rejection)). The walk stops when a level is empty.
- Each object read: its header; a group's links (and the structures that
  hold them); its attributes (and, when dense, their heap and index); a
  dataset's messages ([ims §7.9](../../formats/ims/spec.md#79-source-metadata-structures)'s datasets of every layout; a
  dataset that reading rejects is read as the layout reads one,
  [ims §7.5](../../formats/ims/spec.md#75-datasets-and-chunks)) and, when chunked, its
  chunk index and allocated chunks (any filters, any filter masks); and the
  global heap collections that its attributes' variable-length (16-byte) or
  region reference (12-byte) elements name.

Every structure the walk read is described: the objects of level 0 first, then the others in the
order below; within an object its messages, link and attribute structures, heap blocks, B-tree
nodes, chunk index structures and chunks, and then the global heap collections and their objects,
each in order. The IR's own limits bound them (`records`, `elements`,
[spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)): a file whose description passes one is
refused, naming it. What is not described is a gap.

The objects are numbered (`objects/<i>`) depth first from the root group,
each group's hard links taken in ascending byte order of their names, each
object once; objects the walk read that this order does not reach follow,
in ascending address order. The superblock extension's header, when the
superblock names one, is read as an object's.
