# Zarr v3's source model

The elements of a Zarr v3 source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/zarr3/schema.json`.

## A listed store

A listed store has a store's IR ([design/IR.md §4](../../design/IR.md#4-store-irs)). Its elements are
[Zarr v2's](../zarr2/source-model.md#elements), a node's `zarr.json` read being a **held** object as a `.zarray`
is (a value per top-level member, the rest gaps; one of more than 4096 top-level members one value,
`json`); every other object is referenced, or empty.

## A zip file

A zip file has a file's IR of the zip file ([design/IR.md §1](../../design/IR.md#1-elements)): its leaves
partition the zip file. Types are those of [design/IR.md §3](../../design/IR.md#3-types):

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the zip file, `(0, size)` |
| `end` | value | `{signature:<u4,disk:<u2,cd_disk:<u2,entries_here:<u2,entries:<u2,cd_size:<u4,cd_offset:<u4,comment_length:<u2}` | the EOCD record |
| `end_comment` | value | `ascii[n]` | its comment (when not empty) |
| `zip64_locator` | value | `{signature:<u4,cd_disk:<u4,record_offset:<u8,disks:<u4}` | the ZIP64 EOCD locator (ZIP64 only) |
| `zip64_end` | value | `{signature:<u4,size:<u8,version_made:<u2,version_needed:<u2,disk:<u4,cd_disk:<u4,entries_here:<u8,entries:<u8,cd_size:<u8,cd_offset:<u8}` | the ZIP64 EOCD record's first 56 bytes (ZIP64 only) |
| `central_directory` | struct | | the central directory (when not empty) |
| `central_directory/entries/<i>` | struct | | central directory entry `i`: its `header` (`{signature:<u4,version_made:<u2,version_needed:<u2,flags:<u2,method:<u2,time:<u2,date:<u2,crc32:<u4,compressed_size:<u4,size:<u4,name_length:<u2,extra_length:<u2,comment_length:<u2,disk:<u2,internal:<u2,external:<u4,local_header_offset:<u4}`), `name` (`ascii[n]`), `extra` (`bytes[n]`) and `comment` (`ascii[n]`), each when not empty |
| `entries/<i>` | struct | | the local header and data of central directory entry `i`, for each object of the store that is not empty, `[lho, ds + cs)` |
| `entries/<i>/local_header` | value | `{signature:<u4,version:<u2,flags:<u2,method:<u2,time:<u2,date:<u2,crc32:<u4,compressed_size:<u4,size:<u4,name_length:<u2,extra_length:<u2}` | its local header |
| `entries/<i>/name`, `entries/<i>/extra` | value | `ascii[n]`, `bytes[n]` | its local header's name and extra field (when not empty) |
| `entries/<i>/data` | value or derived | | a node's `zarr.json` read: `ascii[us]` when stored, a derived element of the form `{"transform":"deflate"}` over `[ds, ds + cs)` when deflated; any other object: `bytes[us]` when stored, `bytes[cs]` (its compressed bytes) otherwise |
| `gaps/<offset>` | gap | | bytes no other element claims: the local headers and data of empty objects, ignored entries and superseded entries ([formats/zarr3/spec.md §7.4](../../formats/zarr3/spec.md#74-the-zip-form)), data descriptors, padding |
