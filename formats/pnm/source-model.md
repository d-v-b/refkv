# PNM's source model

The elements of a PNM source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/pnm/schema.json`.

The IR's elements leave nothing out: the header, the raster, and every byte after it.

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)). Types are those of
[design/IR.md §3](../../design/IR.md#3-types), with `n` the header's length and `B` the raster's.

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, `(0, size)` |
| `header` | value | `ascii[n]` | `(0, n)`: the header ([pnm §2](spec.md#2-the-header)), its delimiter included, held |
| `data` | data | | `(n, B)`: the raster; its form's geometry is `{"maxval": m, "samples": s}`, the header's maxval and a pixel's samples, its codec `{"endian": "big"}` for samples of 2 bytes and none for 1, and its recipe `[["src", 0, null]]` |
| `gaps/<offset>` | gap | | bytes no other element claims: those after the raster |
