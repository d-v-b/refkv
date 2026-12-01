# FLAC's source model

The elements of a FLAC source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/flac/schema.json`.

The IR's elements leave nothing out: the tags, the marker, every metadata block and every frame.

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)). Types are those of
[design/IR.md §3](../../design/IR.md#3-types); `n` is a tag's size or a
block's body's, `f` the length of a picture's fields and `d` of its data, `L`
a frame's length.

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, `(0, size)` |
| `id3v2/<k>` | struct | | the `k`-th ID3v2 tag at the start, `k` from 0: the whole tag |
| `id3v2/<k>/header` | value | `{id:ascii[3],version:u1[2],flags:u1,size:u1[4]}` | its 10-byte header |
| `id3v2/<k>/data` | value | `bytes[n]` | its `n` bytes of frames and padding, when `n > 0`, opaque |
| `id3v2/<k>/footer` | value | `bytes[10]` | its footer, when it has one |
| `marker` | value | `ascii[4]` | `fLaC` |
| `metadata/<k>` | struct | | the `k`-th metadata block, `k` from 0: the whole block |
| `metadata/<k>/header` | value | `{type:u1,length:u1[3]}` | its 4-byte header |
| `metadata/<k>/streaminfo` | value | `{min_block_size:>u2,max_block_size:>u2,min_frame_size:u1[3],max_frame_size:u1[3],rate_channels_bits_samples:>u8,md5:bytes[16]}` | a STREAMINFO body |
| `metadata/<k>/padding` | value | `bytes[n]` | a PADDING body, when `n > 0` |
| `metadata/<k>/id` | value | `ascii[4]` | an APPLICATION block's ID |
| `metadata/<k>/data` | value | `bytes[n]` | an APPLICATION block's data, a PICTURE block's picture (`d` bytes), or a reserved type's body, when not empty, opaque |
| `metadata/<k>/seek_points` | value | `{sample:>u8,offset:>u8,samples:>u2}[n / 18]` | a SEEKTABLE body, when `n > 0` |
| `metadata/<k>/vorbis_comment` | value | `bytes[n]` | a VORBIS_COMMENT body, opaque ([flac §5.1](../../formats/flac/spec.md#51-the-root) decodes it) |
| `metadata/<k>/cuesheet` | value | `bytes[n]` | a CUESHEET body, opaque ([flac §5.1](../../formats/flac/spec.md#51-the-root) decodes it) |
| `metadata/<k>/fields` | value | `bytes[f]` | a PICTURE block's fields before its data, opaque ([flac §5.1](../../formats/flac/spec.md#51-the-root) decodes them) |
| `frames` | struct | | the frames: from the first's start to the last's end |
| `frames/<j>` | data | | frame `j`, `j` from 0, `(offset, L)`, header and footer included; its form's geometry is `{"samples": B, "channels": C}` (`B` its block size; no data type, which is the plan's, [design/IR.md §2](../../design/IR.md#2-forms-and-recipes)), its codec `{"name": "flac", "sample_rate": r, "bits_per_sample": b}`, and its recipe `[["src", 0, null]]` |
| `id3v1` | value | `{tag:ascii[3],title:cstr[30],artist:cstr[30],album:cstr[30],year:ascii[4],comment:cstr[30],genre:u1}` | the ID3v1 tag, `(size − 128, 128)`, when there is one |
