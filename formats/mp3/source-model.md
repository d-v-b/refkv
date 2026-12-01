# MP3's source model

The elements of an MP3 source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/mp3/schema.json`.

Nothing is left out: the tags, the info frame, every audio frame, and every byte between or after
them.

## Elements

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)). Types are those of
[design/IR.md §3](../../design/IR.md#3-types); `n` is a tag's size, `L` a
frame's length.

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, `(0, size)` |
| `id3v2/<k>` | struct | | the `k`-th ID3v2 tag at the start, `k` from 0: the whole tag |
| `id3v2/<k>/header` | value | `{id:ascii[3],version:u1[2],flags:u1,size:u1[4]}` | its 10-byte header |
| `id3v2/<k>/data` | value | `bytes[n]` | its `n` bytes of frames and padding, when `n > 0`, opaque |
| `id3v2/<k>/footer` | value | `bytes[10]` | its footer, when it has one |
| `info` | value | `bytes[L]` | the info frame ([mp3 §2](../../formats/mp3/spec.md#2-frames)), when the stream starts with one |
| `frames` | struct | | the audio frames: from the first's start to the last's end |
| `frames/<j>` | data | | audio frame `j`, `j` from 0, `(offset, L)`, header included; its form's geometry is `{"samples": S, "channels": C}` (no data type: what the decoded samples are stored as is the projection's, [design/IR.md §2](../../design/IR.md#2-forms-and-recipes)), its codec `{"name": "mp3", "version": V, "sample_rate": r}`, and its recipe `[["src", 0, null]]` |
| `id3v1` | value | `{tag:ascii[3],title:cstr[30],artist:cstr[30],album:cstr[30],year:ascii[4],comment:cstr[30],genre:u1}` | the ID3v1 tag, `(size − 128, 128)`, when there is one |
| `ape` | value | `bytes[n]` | the APE tag, header and footer included, when there is one, opaque |
| `gaps/<offset>` | gap | | bytes no other element claims: junk between frames, a truncated last frame, bytes after the last frame |
