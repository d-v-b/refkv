# NIfTI's source model

The elements of a NIfTI source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/nifti/schema.json`.

The IR's elements leave nothing out: the header, the extender, the extensions, the voxel data, and
every byte between and after them.

## Elements

Paths are relative to the IR's root, whose path is `""`; `<i>` is a decimal
name index ([design/IR.md §1](../../design/IR.md#1-elements)). Types are those of
[design/IR.md §3](../../design/IR.md#3-types), with `E` the file's byte order
(`<` little, `>` big).

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, `(0, size)` |
| `header` | value | record | `(0, L)`: the header as one record, a field per field of [nifti §2](../../formats/nifti/spec.md#2-the-header) in its order and named as there: `Ei2`, `Ei4`, `Ei8`, `u1`, `Ef4` or `Ef8` for its type (`[k]` for `T[k]`), and `cstr[k]` for `char[k]` |
| `extender` | value | `u1[4]` | `(L, 4)`: the extender bytes |
| `extensions/<i>` | value | record | extension `i` of the chain, when the extender's first byte is not 0: `{esize:Ei4,ecode:Ei4,data:cstr[d]}` for the ecodes of text extensions, 4 (AFNI, XML), 6 (comment), 8 (XCEDE, XML), 32 (CIFTI, XML) and 44 (MRS, JSON), `{esize:Ei4,ecode:Ei4,data:bytes[d]}` for the others, and `{esize:Ei4,ecode:Ei4}` when `d` is 0, `d = esize − 8` |
| `voxels` | data | | `(v, B)`: the voxel data; its form's geometry is `{"datatype": c, "samples": s}` ([nifti §3](../../formats/nifti/spec.md#3-data-types)), `c` the header's `datatype` code, in place of a data type (an output's data type is its projection's, [design/IR.md §2](../../design/IR.md#2-forms-and-recipes)), its codec `{"endian": "little" \| "big"}`, and its recipe `[["src", 0, null]]` |
| `gaps/<offset>` | gap | | bytes no other element claims: padding, bytes the chain does not hold before the voxel data, and bytes after it |

**The chain** of extensions is [nifti §7.1](../../formats/nifti/spec.md#71-header)'s.

A file gzipped whole ([nifti §7.4](../../formats/nifti/spec.md#74-gzipped-files)) has one element beside the root: `voxels`, of
extent `(0, size)`, the gzip stream, its codec `{"encoding": "gzip", "endian": "little" \| "big",
"skip": v}`. The file's bytes do not show the header, so [`NiftiRoot`](../../formats/nifti/spec.md#type-niftiroot) is all that holds it.

A pair's IR ([nifti §7.5](../../formats/nifti/spec.md#75-header-and-image-pairs)) is a store's
([design/IR.md §4](../../design/IR.md#4-store-irs)): these elements lie in its objects ([below](#a-pairs-objects)).
## A pair's objects

The objects of a pair's store IR ([design/IR.md §4](../../design/IR.md#4-store-irs)): the header file, of at
most 2^24 bytes ([nifti §7.5](../../formats/nifti/spec.md#75-header-and-image-pairs)), held, and the
image file described in place.

| object | elements |
|---|---|
| the header file, held | `header`, `extender` and `extensions/<i>` as [the elements](#elements) give them, `gaps/<offset>` for the bytes after the chain |
| the image file, described in place | `voxels`, of extent `(v, B)`, and `gaps/<offset>` for the bytes before and after them |
