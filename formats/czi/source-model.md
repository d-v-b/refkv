# CZI's source model

The elements of a CZI source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/czi/schema.json`.

Nothing is left out, deleted and unreferenced segments, spare bytes and dead space included.

## Elements

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)); `<i>`, `<k>` are decimal name indexes.
Every segment struct's extent is its 32-byte header and its allocated
size (or the header alone when the allocation does not lie within the
file), and holds `header`, a value of type
`{id:cstr[16],allocated_size:<i8,used_size:<i8}`.

| path | kind | type | what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, extent `(0, size)` |
| `file_header` | struct | | the `ZISRAWFILE` segment |
| `file_header/fields` | value | record | its fields (version, GUIDs, FilePart, the positions of the directory, metadata and attachment directory segments, UpdatePending) |
| `directory` | struct | | the `ZISRAWDIRECTORY` segment |
| `directory/entry_count` | value | `<i4` | `N` |
| `directory/entries/<i>` | value | record | entry `i`'s 32 bytes (schema, pixel type, FilePosition, FilePart, compression, pyramid type, spare, dimension count) |
| `directory/dimensions/<i>` | value | `{dimension:ascii[4],start:<i4,size:<i4,start_coordinate:<f4,stored_size:<i4}[d]` | entry `i`'s dimension entries |
| `subblocks/<i>` | struct | | the `ZISRAWSUBBLOCK` segment entry `i` names; an alias when an earlier entry names the same segment |
| `subblocks/<i>/sizes` | value | `{metadata_size:<i4,attachment_size:<i4,data_size:<i8}` | its sizes |
| `subblocks/<i>/entry`, `subblocks/<i>/dimensions` | value | as the directory's | its own copy of its entry |
| `subblocks/<i>/metadata` | value | `ascii[m]` | its metadata |
| `subblocks/<i>/data` | data | | a placed subblock's pixels ([czi §3.2](../../formats/czi/spec.md#32-conforming-and-unplaced-subblocks)): after a Zstd1 header, or the first `w × h × q` bytes of uncompressed data; form geometry `{"shape": [h, w(, samples)], "pixel_type", "compression"}`, in the file's terms, and a codec only when its codec header says more: `{"lossless": true}` for a lossless JpgFile stream, `{"hi_lo_byte_unpacking": true}` for Zstd1's hi-lo packing; the data type and codecs of [czi §3.1](../../formats/czi/spec.md#31-pixel-types-and-codecs) are the projection's ([design/IR.md §2](../../design/IR.md#2-forms-and-recipes)) |
| `subblocks/<i>/data` | value | `bytes[n]` | an unplaced subblock's data |
| `subblocks/<i>/zstd1_header` | value | `bytes[n]` | a Zstd1 subblock's header |
| `subblocks/<i>/trailing` | value | `bytes[n]` | uncompressed data after the pixels |
| `subblocks/<i>/attachment` | value | `bytes[a]` | its attachment |
| `metadata` | struct | | the `ZISRAWMETADATA` segment |
| `metadata/sizes` | value | `{xml_size:<i4,attachment_size:<i4}` | |
| `metadata/xml`, `metadata/attachment` | value | `ascii[n]`, `bytes[n]` | the metadata XML ([czi §2.7](../../formats/czi/spec.md#27-the-metadata-xml)) and its attachment |
| `attachment_directory` | struct | | the `ZISRAWATTDIR` segment |
| `attachment_directory/entry_count` | value | `<i4` | `K` |
| `attachment_directory/entries/<k>` | value | record (A1) or `bytes[128]` | entry `k` |
| `attachments/<k>` | struct | | the `ZISRAWATTACH` segment entry `k` names (an alias when an earlier entry names it) |
| `attachments/<k>/data_size`, `attachments/<k>/entry` | value | `<i8`, record | |
| `attachments/<k>/data` | struct, value or derived | | the attachment data: for TimeStamps and FocusPositions, a struct of `size` (`<i4`), `count` (`<i4`) and `values` (`<f8[n]` or `<f4[n]`); for an EventList, `size`, `count` and `events` (`{size:<i4,time:<f8,type:<i4,description_size:<i4}[n]`) or `events/<e>` and `descriptions/<e>`; for `Zip-Comp` and `ZIP`, a derived element (transform gzip, not inflated); otherwise `bytes[s]` |
| `segments/<k>` | struct | | the walk's other segments (deleted, or referenced by nothing), in file order, with `header` and `data` (`bytes[n]`) |
| `tail` | value | `bytes[n]` | the bytes after the last segment the walk reads |
| `gaps/<offset>` | gap | | spare bytes, unused allocations and any other bytes no element claims |

## Several files

An image across files ([czi §7.9](../../formats/czi/spec.md#79-several-files)) has a store IR
([design/IR.md §4](../../design/IR.md#4-store-irs)): each file is described in place at its key, under its
object, as a file IR describes the file (above). A file short of planes with no parts has a store
IR too, whose only object is the named file.
