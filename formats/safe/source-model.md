# SAFE's source model

The elements of a SAFE source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/safe/schema.json`.

## The IR in each form

The empty directories and the ignored keys are not objects of the product, so the IR has neither:
a listing's empty `d/` keys and ignored keys are not objects of a store IR
([design/IR.md §4](../../design/IR.md#4-store-irs)).

- **The directory form** is a store input, and its IR a **store IR**
  ([design/IR.md §4](../../design/IR.md#4-store-irs)): every listed object is an
  object of the IR, its key its path, folder markers and empty objects
  included. Of these objects:

  | object | in the IR |
  |---|---|
  | the **XML documents read whole** ([formats/safe/spec.md §8.2](../../formats/safe/spec.md#82-objects-and-reading)): the product metadata, the tile metadata, and, in a run in full, every other XML document (the datastrip metadata, 15–25 MB, among them) | **held**, its bytes too: each has one child, a value `xml` of type `ascii[n]` spanning it |
  | the **band files** | **described in place**: each has the band file's elements below, its leaves partitioning it |
  | every **other object** (the objects of [formats/safe/spec.md §2.1](../../formats/safe/spec.md#21-objects) that are not band files or held XML documents: in a plain run, the XML documents but the product and tile metadata among them) | **referenced**: it has no children |
  | a **folder marker** | it has no children |
  | an **empty object** | it has no children |

- **The zip form** is a file input, and its IR a **file IR** of the
  `.SAFE.zip` file ([design/IR.md §1](../../design/IR.md#1-elements)): its leaves
  partition the zip file. Its elements are the zip file's own structures, and, for each
  object of the product that is not empty, its zip entry: its local header,
  and its data, which is a band file's elements below, an XML document, or
  another object. A deflated XML document is a derived element of transform
  `deflate` (the raw deflate stream of the entry, which a reader inflates
  to the document): its space holds nothing.

## Elements

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)); `<i>`, `<k>`, `<m>` are
decimal name indexes. In the directory form, a band file's elements are below
its object (whose path is its key, [design/IR.md §4](../../design/IR.md#4-store-irs)), at
offsets from its start; in the zip form, below `entries/<i>/data` of its zip
entry, at offsets in the zip file. Types are those of
[design/IR.md §3](../../design/IR.md#3-types).

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the store's root directory (no extent), or the zip file, `(0, size)` |
| `<directory>` | struct | | directory form: a directory of the listing, no extent |
| `<key>` | object | | directory form: the object of that key, `(0, size)` (held, described in place, or referenced, above) |
| `<key>/xml` | value | `ascii[n]` | an XML document read whole: all of it |
| `…/boxes/<i>` | struct | | a band file's box `i` ([formats/safe/spec.md §8.3](../../formats/safe/spec.md#83-band-files)), from offset 0, the `jp2c` box last |
| `…/boxes/<i>/header` | value | `{lbox:>u4,tbox:ascii[4]}`, or `{lbox:>u4,tbox:ascii[4],xlbox:>u8}` | its `LBox`, `TBox` and `XLBox` |
| `…/boxes/<i>/contents` | value | `bytes[n]` | the contents of a box other than `jp2c` (when not empty) |
| `…/boxes/<i>/codestream` | struct | | the `jp2c` box's contents: the codestream `[c0, n)` |
| `…/codestream/soc` | value | `>u2` | SOC |
| `…/codestream/siz` | value | `{marker:>u2,lsiz:>u2,rsiz:>u2,xsiz:>u4,ysiz:>u4,xosiz:>u4,yosiz:>u4,xtsiz:>u4,ytsiz:>u4,xtosiz:>u4,ytosiz:>u4,csiz:>u2,components:{ssiz:u1,xrsiz:u1,yrsiz:u1}[C]}` | the SIZ segment |
| `…/codestream/markers/<m>` | struct | | marker segment `m` of the main header rest `R`, in order |
| `…/markers/<m>/header` | value | `{marker:>u2,length:>u2}` | its marker and length `L` |
| `…/markers/<m>/body` | value | `bytes[L − 2]` | the rest of the segment (when not empty) |
| `…/codestream/tiles/<k>` | struct | | the tile-part of tile `k`, `[s_k, s_k + Psot)` |
| `…/tiles/<k>/sot` | value | `{marker:>u2,lsot:>u2,isot:>u2,psot:>u4,tpsot:u1,tnsot:u1}` | its SOT segment |
| `…/tiles/<k>/body` | data | | its body `[s_k + 12, s_k + Psot)`; form `{"codec":"jpeg2000-tile-part","recipe":[["src",0,null]]}` |
| `…/codestream/eoc` | value | `>u2` | EOC |
| `end` | value | `{signature:<u4,disk:<u2,cd_disk:<u2,entries_here:<u2,entries:<u2,cd_size:<u4,cd_offset:<u4,comment_length:<u2}` | zip form: the EOCD record |
| `end_comment` | value | `ascii[n]` | zip form: its comment (when not empty) |
| `zip64_locator` | value | `{signature:<u4,cd_disk:<u4,record_offset:<u8,disks:<u4}` | zip form: the ZIP64 EOCD locator (ZIP64 only) |
| `zip64_end` | value | `{signature:<u4,size:<u8,version_made:<u2,version_needed:<u2,disk:<u4,cd_disk:<u4,entries_here:<u8,entries:<u8,cd_size:<u8,cd_offset:<u8}` | zip form: the ZIP64 EOCD record's first 56 bytes (ZIP64 only) |
| `central_directory` | struct | | zip form: the central directory (when not empty) |
| `central_directory/entries/<i>` | struct | | its file header `i` |
| `…/entries/<i>/header` | value | `{signature:<u4,version_made:<u2,version_needed:<u2,flags:<u2,method:<u2,time:<u2,date:<u2,crc32:<u4,compressed_size:<u4,size:<u4,name_length:<u2,extra_length:<u2,comment_length:<u2,disk:<u2,internal:<u2,external:<u4,local_header_offset:<u4}` | its 46 bytes |
| `…/entries/<i>/name`, `…/comment` | value | `ascii[n]` | its name and comment (when not empty) |
| `…/entries/<i>/extra` | value | `bytes[n]` | its extra field (when not empty) |
| `entries/<i>` | struct | | zip form: the local header and data of central directory entry `i`, for an object of the product that is not empty, `[lho, ds + cs)` |
| `entries/<i>/local_header` | value | `{signature:<u4,version:<u2,flags:<u2,method:<u2,time:<u2,date:<u2,crc32:<u4,compressed_size:<u4,size:<u4,name_length:<u2,extra_length:<u2}` | its local file header's 30 bytes |
| `entries/<i>/name` | value | `ascii[n]` | the local header's name (when not empty) |
| `entries/<i>/extra` | value | `bytes[n]` | the local header's extra field (when not empty) |
| `entries/<i>/data` | struct | | a band file's data: its elements |
| `entries/<i>/data` | value | `ascii[n]` | a stored XML document |
| `entries/<i>/data` | derived | | a deflated XML document: form `{"transform":"deflate"}` |
| `entries/<i>/data` | value | `bytes[n]` | another object's data |
| `gaps/<offset>` | gap | | bytes no other element claims (in the zip form: the local headers of empty objects and directory entries, data descriptors, padding) |
