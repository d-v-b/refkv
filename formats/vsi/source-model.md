# VSI's source model

The elements of a VSI source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/vsi/schema.json`.

## The store IR

The IR is a **store IR** ([design/IR.md §4](../../design/IR.md#4-store-irs)) whose objects are the files the
profile read: the `.vsi` file, at its key, and each stack's tile file, at its key under the
directories `_<name>_` and `stack<N>`. Every object is **described in place**: its leaves partition
it, and its bytes stay in the file. The elements are determined by the files. A tile file the
profile did not probe (a `frame_t_0.ets` beside a `frame_t.ets`,
[vsi §9.2](../../formats/vsi/spec.md#92-the-tile-files)) is not an object.

## Elements

Paths are relative to the IR's root ([design/IR.md §1](../../design/IR.md#1-elements)),
whose children are the objects and directories; the paths below are
relative to each object. Types are those of [design/IR.md §3](../../design/IR.md#3-types).

In the `.vsi` file:

| path | kind | type | extent: what |
|---|---|---|---|
| `header` | value | `{byte_order:ascii[2],magic:<u2,first_ifd:<u4}` | `(0, 8)`: the TIFF header |
| `tree` | struct | | `(8, size − 8)`: the root container |
| `.../header` | value | `{header_size:<u2,version:<u2,volume_version:<i4,data_offset:<i8,flags:<u4,reserved:<u4}` | a container's 24-byte header |
| `.../fields/<k>` | struct | | field `k` of a container: its region |
| `.../fields/<k>/header` | value | `{type:<u4,tag:<u4,next:<u4,size:<u4}`, or with `tag2:<u4` last | the field's header |
| `.../fields/<k>/value` | value | the field type's (`<i4[n]` for `n` `INT`s, `utf16[n]` for a text, `bytes[n]` for a type the table lacks or a length that is not a multiple of the type's) | a plain field's data, when it has any |
| `.../fields/<k>/container` | struct | | the container a volume, property set or mdim volume holds, with its `header` and `fields/<k>` |
| `.../fields/<k>/ifds/<j>` | struct | | IFD `j` of the chain, in the field's data region or the rest of its region: `entry_count` (`<u2`), `tags/<tag>` (a struct per entry, `tags/<tag>~<d>` for the `d`-th repeat of a tag: `entry`, its 12 bytes, or 8 and the inline `value` and `padding`; `value` for an out-of-line value), `next_ifd` (`<u4`), and `strips/<s>` or `tiles/<s>`, data elements, the strips |
| `.../fields/<k>/exif/<j>` | struct | | the EXIF IFD of IFD `j`, likewise (no strips) |
| `.../gaps/<offset>` | gap | | bytes of a region no element claims (padding, an IFD's out-of-line values outside its region) |

A strip's form is `{"geometry": {"shape": [rows, cols], "samples": S, "bits": b}, "codec": {"compression": C}, "recipe": R}`,
`R` `[["src", 0, null]]`, or, for a JPEG strip of over 2 bytes with a
prefix ([vsi §4.3](../../formats/vsi/spec.md#43-the-macro-image)), `[["src", 0, 2], ["shared", x], ["src", 2, null]]`,
`x` the prefix as a shared data source.

In a tile file:

| path | kind | type | extent: what |
|---|---|---|---|
| `header` | value | `{magic:ascii[4],header_size:<i4,version:<i4,coordinates:<i4,ets_offset:<i8,ets_size:<i4,reserved:<i4,tiles_offset:<i8,tiles:<i4,reserved2:<i4,size:<i8,reserved3:bytes[8]}` | `(0, 64)`: the SIS header |
| `ets` | value | `{magic:ascii[4],version:<i4,pixel_type:<i4,channels:<i4,colorspace:<i4,compression:<i4,quality:<i4,tile_width:<i4,tile_height:<i4,tile_depth:<i4,pixel_info_hints:<i4[17],background:bytes[40],component_order:<i4,use_pyramid:<i4,reserved:bytes[28],dimensions:<i4,dimension_sizes:<i4[10]}` | `(ets_offset, 228)`: the ETS header |
| `ets_extra` | value | `bytes[ets_size − 228]` | the rest of the ETS header, when `ets_size > 228` |
| `directory` | value | `{coordinates:<i4,coordinate:<i4[n],offset:<i8,size:<i4,index:<i4}[tiles]` | `(tiles_offset, tiles × (20 + 4n))`: the tile directory, when there are tiles |
| `tiles/<k>` | data | | tile `k` of the directory, `(offset, size)`; its form `{"geometry": {"shape": [th, tw], "samples": S, "bits": 8 × bytes}, "codec": {"compression": "raw" \| "jpeg" \| "jpeg2000" \| "ljpeg" \| "png" \| "bmp"}, "recipe": [["src", 0, null]]}` |
| `gaps/<offset>` | gap | | bytes no other element claims |
