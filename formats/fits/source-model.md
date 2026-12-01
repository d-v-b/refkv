# FITS's source model

The elements of a FITS source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/fits/schema.json`.

The IR of a compressed file ([fits §2.1](../../formats/fits/spec.md#21-a-compressed-file)) rebuilds
the compressed file, byte for byte.

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)). Types are those of
[design/IR.md §3](../../design/IR.md#3-types). For HDU `i`, with `k` its
header's blocks, `D` its data bytes ([fits §9.3](../../formats/fits/spec.md#93-checks)), `p` its padding
to the block boundary (shorter at a truncated end of file), `N1` and `N2` a
table's `NAXIS1` and `NAXIS2`, `g = THEAP − N1 × N2` and `H` its heap's
length ([fits §4](../../formats/fits/spec.md#4-tables)):

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, `(0, size)` |
| `stream` | derived | | a compressed file, whole, `(0, size)`, its form `{"transform": "gunzip", "size": U}` (`"bunzip2"` for bzip2), `U` the decoded file's bytes. The elements below are then under it, their paths starting `stream/`, their extents in its space ([design/IR.md §1](../../design/IR.md#1-elements)) |
| `hdus/<i>` | struct | | HDU `i`: from its first header byte to the end of its padding |
| `hdus/<i>/header` | value | `{card:ascii[80]}[36k]` | the header's blocks, the `END` card and the blank padding cards included |
| `hdus/<i>/data` | data | | an image's `D` bytes, when `D > 0`: its form's geometry is `{"bitpix": B, "shape": S}` ([fits §3.1](../../formats/fits/spec.md#31-the-array)), `B` its BITPIX, in place of a data type (an output's data type is its projection's, [design/IR.md §2](../../design/IR.md#2-forms-and-recipes)), its codec `{"endian": "big"}`, its recipe `[["src", 0, null]]` |
| `hdus/<i>/rows` | data | | a table's `N1 × N2` bytes, when not 0, as a `struct` or as bytes: geometry `{"rows": N2, "row_bytes": N1}`, recipe `[["src", 0, null]]` |
| `hdus/<i>/gap` | value | `bytes[g]` | the `g` bytes between the rows and the heap, when `g > 0` |
| `hdus/<i>/heap` | data | | a table's heap, when `H > 0`: geometry `{"bytes": H}`, recipe `[["src", 0, null]]` |
| `hdus/<i>/table` | value | record `[N2]` | a tile-compressed image's main table, one record per tile typed from its columns in row order (`COMPRESSED_DATA:{n:>i4,o:>i4}` for a `P` descriptor, `>i8` for `Q`; `ZSCALE:>f8`, `ZZERO:>f8`, `ZBLANK:>i4`), held by the parser |
| `hdus/<i>/heap/<j>` | data | | chunk `j` of a tile-compressed image ([fits §3.3](../../formats/fits/spec.md#33-tile-compressed-images)): from its first present tile's start to its last's end, geometry `{"tiles": [first, N]}`, recipe `[["src", 0, null]]` when the tiles are adjacent, else one `["src", o, n]` per tile; a chunk without a tile has none |
| `hdus/<i>/pad` | value | `bytes[p]` | the data's padding, when `p > 0` |
| `gaps/<offset>` | gap | | bytes after the last HDU (the standard's special records); heap bytes no tile uses |
