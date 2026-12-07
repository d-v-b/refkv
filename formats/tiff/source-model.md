# TIFF's source model

The elements of a TIFF source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/tiff/schema.json`.

Nothing is left out, layout and dead space included (they are elements too, the dead space as
gaps).

## Elements

Paths are relative to the IR's root, whose path is `""`; `<i>`, `<j>`,
`<tag>` are decimal name indexes ([design/IR.md §1](../../design/IR.md#1-elements)). Types are those of [design/IR.md §3](../../design/IR.md#3-types), with `E` the
file's byte order (`<` little, `>` big), `W` the offset type (`u4`, or `u8`
for BigTIFF) and `C` the entry-count type (`u2`, or `u8`).

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, `(0, size)` |
| `header` | struct | | the header (8 or 16 bytes) |
| `header/byte_order` | value | `ascii[2]` | `II` or `MM` |
| `header/magic` | value | `Eu2` | 42 or 43 |
| `header/offset_size`, `header/reserved` | value | `Eu2` | BigTIFF only |
| `header/first_ifd` | value | `EW` | the first IFD's offset |
| `ifds/<i>` | struct | | main-chain IFD `i` ([tiff §2](../../formats/tiff/spec.md#2-the-source)): its entry count, entries and next-IFD offset |
| `…/entry_count` | value | `EC` | the entry count `n` |
| `…/tags/<tag>` | struct | | the first entry of tag `<tag>` (12 or 20 bytes); a later one of the same tag is `…/tags/<tag>~<k>`, `k` = 1, 2, … |
| `…/tags/<tag>/entry` | value | record | the entry's tag, field type and count (`{tag:Eu2,type:Eu2,count:EW}`), with `offset:EW` when the value is out of line, or `field:bytes[4\|8]` when the field type is unknown |
| `…/tags/<tag>/value` | value | by field type | the value: in the entry's field (the bytes it uses; the rest of the field is a gap), or at its offset when it lies within the file. Its type is `ascii[n]` (ASCII), `u1[n]`, `i1[n]` (one-byte integers, which have no byte order), `Eu2[n]`, `Eu4[n]`, `Eu8[n]`, `Ei2[n]` … (larger integers), `Eu4[n,2]`, `Ei4[n,2]` (rationals), `Ef4[n]`, `Ef8[n]`, or `bytes[n]` (UNDEFINED) |
| `…/next_ifd` | value | `EW` | the next-IFD offset |
| `…/tiles`, `…/strips` | struct | | an IFD's tiles or strips (by its TileOffsets and TileByteCounts, or StripOffsets and StripByteCounts), when it has both tables |
| `…/tiles/<j>`, `…/strips/<j>` | data | | tile or strip `j`, when its byte count is not 0 and it lies within the file; its form's geometry is `{"shape": [rows, columns], "samples": s, "bits": b}` (`rows`, `columns`: a tile's TileLength and TileWidth, which a member of `…/strips` has too in a tiled IFD ([tiff §2](../../formats/tiff/spec.md#2-the-source)) without `…/tiles`, the tiles its stored-array description takes them for ([stored-array §7](../../spec/stored-array.md#7-the-formats)); a strip's RowsPerStrip, or ImageLength without one, and ImageWidth, the same for a short last strip), its codec `{"compression": c}`, and its recipe the bytes (`[["src", 0, null]]`), or, when the IFD's JPEG prefix `P` (a [`TiffJpegPrefix`](../../formats/tiff/spec.md#type-tiffjpegprefix): for JPEG (7), the Adobe marker for 3 samples, then the JPEGTables, when the IFD has them, without their SOI and EOI; empty for every other compression) is not empty and the tile or strip is more than 2 bytes, the first 2 bytes, `P` (shared byte string `x`, [design/IR.md §2](../../design/IR.md#2-forms-and-recipes)), and the rest: `[["src", 0, 2], ["shared", x], ["src", 2, null]]` |
| `…/subifds/<j>` | struct | | SubIFD `j` of the IFD (to depth 4), as an IFD |
| `…/exif`, `…/gps`, `…/interoperability`, `…/ifd_<tag>` | struct | | the IFD a pointer tag ([Which IFDs](#which-ifds)) leads to (`…/<name>/<j>` when the tag has several values), as an IFD |
| `imagej/planes/<p>` | alias, or struct | | plane `p` of an ImageJ hyperstack ([tiff §4.1](../../formats/tiff/spec.md#41-planes)): an alias of its main-chain IFD; of a stack in one IFD, plane 0 is an alias of IFD 0 and each later plane a struct |
| `imagej/planes/<p>/strips/<j>` | data | | strip `j` of plane `p ≥ 1` of a stack in one IFD: the bytes of IFD 0's strip `j` shifted by `p × P` ([tiff §4.1](../../formats/tiff/spec.md#41-planes)), with that strip's form |
| `gaps/<offset>` | gap | | bytes no other element claims (padding, unused space, image data of tables that do not lie within the file) |

An IFD whose tile (or strip) tables are at the offsets of an earlier IFD's,
with the same counts and codec, names that IFD's `tiles` by an alias. An
element whose bytes an earlier element claims (an IFD read twice through a
pointer, a tile at another's offset) is an alias of that element.

## Which IFDs

The IFDs of [tiff §2](../../formats/tiff/spec.md#2-the-source), at depth 0 (`ifds/<i>`) and their SubIFDs (to depth 4, the budget `max_depth`); then
the IFDs that these pointer tags lead to, each named in [Elements](#elements) as shown (a name
without `<j>` becomes `…/<name>/<j>` when the tag has several values):

| tag | name | followed when | element |
|---|---|---|---|
| 330 | SubIFDs | its field type is an unsigned integer type | `…/subifds/<j>` |
| 34665 | ExifIFD | its field type is an unsigned integer type | `…/exif` |
| 34853 | GPSIFD | its field type is an unsigned integer type | `…/gps` |
| 40965 | InteroperabilityIFD | its field type is an unsigned integer type | `…/interoperability` |
| 400 | GlobalParametersIFD | its field type is LONG | `…/ifd_400` |
| any other | | its field type is IFD (13) or IFD8 (18), and it is neither a tag the layout uses nor a layout table | `…/ifd_<tag>` |

The IFDs of [tiff §2](../../formats/tiff/spec.md#2-the-source) are visited in order (each
IFD, then its SubIFDs, depth first), and each pointer value in order; an IFD
that a value leads to is read when it lies within the file, has at least one
entry and does not overlap an IFD already read; an IFD already read is an
alias. Each offset not read yet is tried, at most 10000 of them, the budget `max_tries`;
an IFD read is at depth at most 4, the budget `max_depth`; and at most 100000 IFDs are read,
the budget `max_ifds` ([spec/zarrify.md §1.10](../../spec/zarrify.md#110-limits)). The
10001st offset tried, or an offset within the file that a pointer tag of an IFD at depth 4
gives and that no pointer has tried before, refuses the input (one tried before is tried again: raising
the budget would read nothing new there) with a budget error naming the budget (`budget: more than 10000
offsets tried for the IFDs pointer tags lead to (limit "tiff.max_tries")`, `budget: the IFD at
<offset> leads to IFDs more than 4 levels below the main chain (limit "tiff.max_depth")` at the
defaults; a refinement's are named after it, `ndpi.max_tries`).

## Values

An entry's value is an element when it lies within the file. Its bytes are
in the source. A producer reads every IFD's tile and strip tables whose tiles or strips
it lists ([Elements](#elements)), and the values of the tags the profile reads (the table's of
[tiff §2](../../formats/tiff/spec.md#2-the-source), the layout's, and the pointer tags' of
[Which IFDs](#which-ifds)), whatever their size, and holds them as their elements' values.
