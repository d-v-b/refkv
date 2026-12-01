# NDPI's source model

The elements of an NDPI source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/ndpi/schema.json`.

It is [TIFF's source model](../tiff/source-model.md) read in NDPI's layout. Nothing is
left out, layout and dead space included (they are elements too, the dead
space as gaps): a level's strip, its JPEG header, restart markers and EOI
included, is one element, which the chunks of [ndpi §4](../../formats/ndpi/spec.md#4-the-image) cut along McuStarts.

## Elements

Paths are relative to the IR's root, whose path is `""`; `<i>`, `<j>`,
`<tag>` are decimal name indexes ([design/IR.md §1](../../design/IR.md#1-elements)). Types are those of [design/IR.md §3](../../design/IR.md#3-types);
an NDPI is little-endian.

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, `(0, size)` |
| `header` | struct | | the header, bytes 0 to 12 |
| `header/byte_order` | value | `ascii[2]` | `II` |
| `header/magic` | value | `<u2` | 42 |
| `header/first_ifd` | value | `<u8` | the first IFD's offset `V` ([ndpi §7](../../formats/ndpi/spec.md#7-ndpi-profile)) |
| `ifds/<i>` | struct | | main-chain IFD `i` ([ndpi §2](../../formats/ndpi/spec.md#2-the-source)): its entry count, entries, next-IFD offset and high words, `2 + 16 n + 8` bytes for `n` entries |
| `…/entry_count` | value | `<u2` | the entry count `n` |
| `…/tags/<tag>` | struct | | the first entry of tag `<tag>` (12 bytes); a later one of the same tag is `…/tags/<tag>~<k>`, `k` = 1, 2, … |
| `…/tags/<tag>/entry` | value | record | the entry's tag, field type and count (`{tag:<u2,type:<u2,count:<u4}`), with `offset:<u4` (the low 32 bits of the value's offset) when the value is out of line, or `field:bytes[4]` when the field type is unknown |
| `…/tags/<tag>/value` | value | by field type | the value: in the entry's field (the bytes it uses; the rest of the field is a gap), or at its offset `low + high × 2^32` when it lies within the file, as an ASCII value always is ([ndpi §7](../../formats/ndpi/spec.md#7-ndpi-profile)); its type as in the [TIFF source model](../tiff/source-model.md#elements) (`<u4[n]`, `<u4[n,2]`, `<f4[n]`, …) |
| `…/tags/<tag>/high` | value | `<u4` | the entry's **high word**, after the next-IFD offset: the high 32 bits of an out-of-line value's offset, and of an in-line LONG or IFD of count 1 but for the high tables ([ndpi §7](../../formats/ndpi/spec.md#7-ndpi-profile)) |
| `…/next_ifd` | value | `<u8` | the next-IFD offset |
| `…/strips` | struct | | an IFD's strips (by StripOffsets, with high words, and StripByteCounts), when it has both tables |
| `…/strips/<j>` | data | | strip `j`, when its byte count is not 0 and it lies within the file; its form's geometry is `{"shape": [rows, columns], "samples": s, "bits": b}`, its codec `{"compression": c}`, and its recipe its bytes: a level's strip is a whole JPEG or JPEG XR stream |
| `…/tiles` | struct | | an IFD's tiles (by TileOffsets and TileByteCounts, with OffsetHighBytes and ByteCountHighBytes, [ndpi §7](../../formats/ndpi/spec.md#7-ndpi-profile)), when it has both tables |
| `…/tiles/<j>` | data | | tile `j`, when its byte count is not 0 and it lies within the file; its form as a strip's, the shape `[TileLength, TileWidth]`; `s` and `b` are the tags', which a JPEG XR stream need not hold ([ndpi §3](../../formats/ndpi/spec.md#3-levels)) |
| `…/subifds/<j>`, `…/exif`, `…/gps`, `…/interoperability`, `…/ifd_<tag>` | struct | | the IFD a pointer tag ([Which IFDs](#which-ifds)) leads to (`…/<name>/<j>` when the tag has several values), as an IFD |
| `gaps/<offset>` | gap | | bytes no other element claims (padding, unused space, bytes 12 to 16 when no element claims them) |

An IFD whose strip (tile) tables, and their high bytes, are at the offsets
of an earlier IFD's, with the same counts and codec, names that IFD's
`strips` (`tiles`) by an alias. An element
whose bytes an earlier element claims (an IFD read twice through a pointer,
a strip at another's offset) is an alias of that element.

## Which IFDs

The IFDs of [ndpi §2](../../formats/ndpi/spec.md#2-the-source), the main chain, at depth 0 (`ifds/<i>`); then the IFDs that
pointer tags lead to, as the [TIFF source model](../tiff/source-model.md#which-ifds)
says, with these differences:
- the main-chain IFDs are the only IFDs of the tree: an NDPI's SubIFDs tag
  (330) is followed like the other pointer tags;
- the other pointer tags of type IFD or IFD8 are those that are neither in
  the table of [ndpi §2](../../formats/ndpi/spec.md#2-the-source) nor layout tags, McuStarts (65426) and McuStartsHighBytes
  (65432) among the latter;
- every IFD is read in NDPI's layout ([ndpi §7](../../formats/ndpi/spec.md#7-ndpi-profile)): one a pointer leads to is read
  when its offset is at least 16 and its entry count, entries, next-IFD
  offset and high words lie within the file, has at least one entry, and
  overlaps no IFD already read; an in-line LONG or IFD of count 1 leads to
  `low + high × 2^32`, and an out-of-line value is at its 64-bit offset.

## Values

An entry's value is an element when it lies within the file. Its bytes are
in the source. A value element holds the bytes of its extent: an in-line
LONG or IFD of count 1 holds its low 32 bits, and its `high` sibling the
rest.
