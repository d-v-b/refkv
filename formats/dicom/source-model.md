# DICOM's source model

The elements of a DICOM source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/dicom/schema.json`.

Nothing is left out: the preamble, the File Meta Information, every data element at every depth
(group lengths, offset tables, duplicates, private and padding elements included), the items and
delimiters of sequences and fragments, the pixel data, the elements after it, the trailing bytes and
any other bytes, as gaps.

## Elements

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)); `<i>`, `<j>`, `<k>`, `<f>`
are decimal name indexes; `<tag>` is a tag as 8 uppercase hexadecimal digits
(`00280010`); `E` is the byte order of the dataset (`<` little, `>` big),
and of the items of a fragment sequence. Each dataset's elements are walked
as [dicom §7.3](../../formats/dicom/spec.md#73-datasets-and-sequences) and **Sequences that the profile does not walk**
([dicom §5.2](../../formats/dicom/spec.md#52-the-datasets-as-json)) say, every sequence that parses a struct.

| path | kind | type | what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, extent `(0, size)` |
| `preamble` | value | `bytes[128]` | the preamble |
| `magic` | value | `ascii[4]` | `DICM` |
| `meta` | struct | | the File Meta Information, as a dataset |
| `dataset` | struct | | the top-level dataset: its elements to Pixel Data, Pixel Data, and the elements after it that parse ([dicom §5.2](../../formats/dicom/spec.md#52-the-datasets-as-json), **After Pixel Data**) |
| `<d>/<tag>` | value | `{H,v:T}` | an element of a dataset `<d>` of defined length that is not a sequence (or a sequence that breaks a rule, `T` then `bytes[n]`): its header fields `H` and its value `v` |
| `<d>/<tag>` | struct | | a sequence: `header` (a value `{H}`), its items, and `end` (`{group:Eu2,element:Eu2,length:Eu4}`, the sequence delimiter) when its length is undefined |
| `<d>/duplicates/<k>/<tag>` | | | the `k`-th element of `<d>`, in file order, whose tag an earlier element of `<d>` has (an omitted offset table counting as the earlier one); `duplicates/<k>` is a struct holding it |
| `<d>/FFFCFFFC~<k>` | value | | the `k`-th later Data Set Trailing Padding of `<d>` (padding is never a duplicate) |
| `<s>/<i>` | struct | | item `i` of a sequence `<s>`: `header` (`{group:Eu2,element:Eu2,length:Eu4}`), its dataset's elements, and `end` (the item delimiter) when its length is undefined |
| `dataset/7FE00010` | struct | | the top-level Pixel Data: `header` (`{H}`), then its value (below) |
| `dataset/7FE00010/frames/<f>` | data | | native pixel data: frame `f`, its `F` bytes ([dicom §7.5](../../formats/dicom/spec.md#75-frames)), or for 1-bit frames that do not all start on a byte, the one element `frames/0`, every frame's bits; its form's codec is `{"transfer_syntax": T}`, as a fragment's is |
| `dataset/7FE00010/padding` | value | `bytes[1]` | native pixel data's one byte `00` past the frames |
| `…/offset_table` | struct | | encapsulated pixel data's first item: `header` and `offsets` (`Eu4[k]`, or `bytes[n]` when its length is not a multiple of 4) |
| `…/fragment_headers/<j>` | value | `{group:Eu2,element:Eu2,length:Eu4}` | the item header of fragment `j` (after the offset table), or, with an Extended Offset Table, of frame `j` when the frames' headers are item headers |
| `dataset/7FE00010/fragments/<j>` | data | | fragment `j`'s data, when not empty (with an Extended Offset Table, frame `j`'s); its form's geometry is `{"rows", "columns", "samples", "bits_allocated", "pixel_representation", "photometric"}`, its codec `{"transfer_syntax": T}`, `T` the Transfer Syntax UID (the Zarr codecs that decode it are the projection's, [design/IR.md §2](../../design/IR.md#2-forms-and-recipes)), its recipe the whole range |
| `<d>/7FE00010/fragments/<j>` | value | `bytes[n]` | the fragments of Pixel Data nested in an item (an icon image) |
| `…/end` | value | `{group:Eu2,element:Eu2,length:Eu4}` | the fragment sequence's delimiter |
| `pixel_extra` | value | `bytes[n]` | native pixel data past the frames, when not one byte `00` |
| `pixel_unreferenced/<k>` | value | `bytes[n]` | with an Extended Offset Table, the bytes before the `k`-th frame's item in order of offset, when not empty ([dicom §5.2](../../formats/dicom/spec.md#52-the-datasets-as-json)) |
| `trailing` | value | `bytes[n]` | the bytes from where the elements after Pixel Data stop to the end of the file |
| `gaps/<offset>` | gap | | any other bytes no element claims |

The header fields `H`:

| element | `H` |
|---|---|
| explicit VR | `group:Eu2,element:Eu2,vr:ascii[2],length:Eu2` |
| explicit VR, the VRs with a 4-byte length | `group:Eu2,element:Eu2,vr:ascii[2],reserved:Eu2,length:Eu4` |
| implicit VR | `group:Eu2,element:Eu2,length:Eu4` |

A value's type `T` is by its VR (the element's, or for one in
implicit VR or of VR `UN` the data dictionary's, [dicom §5.2](../../formats/dicom/spec.md#52-the-datasets-as-json),
else `UN`), for its `n` bytes:

| VR | `T` |
|---|---|
| a text VR: `AE AS CS DA DS DT IS LO LT PN SH ST TM UC UI UR UT` | `cstr[n]` (its text to its padding NUL, and any byte after it kept) |
| `AT` | `Eu2[n/4,2]` |
| `FL`, `FD`, `SL`, `SS`, `UL`, `US`, `SV`, `UV` | `Ef4`, `Ef8`, `Ei4`, `Ei2`, `Eu4`, `Eu2`, `Ei8`, `Eu8` respectively, of `n` over the value size values |
| any other, and when the length is not a multiple of the value size | `bytes[n]` |

A value of explicit VR `UN` is in little endian (`E` is `<` for
its `v`), as [dicom §5.2](../../formats/dicom/spec.md#52-the-datasets-as-json) reads it.

Items of one sequence that are identical, byte for byte, at one stride, and
native frames, fold into runs. The VR of an element, its encoding and its
value are all in the IR (types and extents) and the source: the parser
builds the DICOM JSON of [dicom §5.2](../../formats/dicom/spec.md#52-the-datasets-as-json) from them, the members
the root leaves out included. An attribute's path (**Paths** of
[dicom §5.2](../../formats/dicom/spec.md#52-the-datasets-as-json)) is the path of its element in the
IR.
