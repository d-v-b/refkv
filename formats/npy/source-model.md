# NumPy's source model

The elements of a NumPy source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/npy/schema.json`.

The IR's elements leave nothing out: the preamble and header of every NPY
array the profile read, every member (a deflated member's preamble, header and data are in
what its deflate data inflates to, and are elements of that space), the ZIP structures, and
every byte between or after them. An array is **presented** here when the parser's `arrays` has it
([spec.md §8.6](spec.md#86-the-description)), which includes those an output leaves out, such as one at `refkv_source`.

Paths are relative to the IR's root, whose path is `""`
([design/IR.md §1](../../design/IR.md#1-elements)). Types are those of
[design/IR.md §3](../../design/IR.md#3-types). In a `.npy` file the NPY elements are the
root's children, at offsets from 0; in a `.npz` archive, a member's, below its entry's
`data`: a stored member's at its offsets in the file, and a deflated member's in the space of
its `data` element ([design/IR.md §1](../../design/IR.md#1-elements)), at its offsets in what
its deflate stream inflates to.

| path | kind | type | extent: what |
|---|---|---|---|
| `""` | struct | | the root: the whole file, `(0, size)` |
| `…/preamble` | value | `{magic:bytes[6],major:u1,minor:u1,header_length:<u2}`, or `<u4` for `header_length` | its preamble, `(o, p)` |
| `…/header` | value | `ascii[n]` | its header, `(o + p, n)`, when `n > 0` |
| `…/data` | data | | its data, `(o + p + n, B)`, when it is presented and `B > 0`; its form is its recipe alone, `{"recipe": [["src", 0, null]]}`: its type, order and shape are its header's, and an output's data type and codec are its projection's ([design/IR.md §2](../../design/IR.md#2-forms-and-recipes)) |
| `end`, `end_comment`, `zip64_locator`, `zip64_end`, `central_directory/**` | | | a `.npz` archive's end records and central directory, as [SAFE's source model](../safe/source-model.md) names the zip form's |
| `entries/<i>` | struct | | a `.npz` archive's central directory entry `i`: its local header and data, `[lho, ds + cs)` |
| `entries/<i>/local_header`, `…/name`, `…/extra` | value | | as [SAFE's source model](../safe/source-model.md) names them |
| `entries/<i>/data` | struct | | a stored member whose preamble and header were read, `(ds, cs)`: the NPY elements above |
| `entries/<i>/data` | derived | | a deflated member, `(ds, cs)`. One whose preamble and header were read has the form `{"transform":"deflate","prefix":p + n}`, with `"size":us` when its array is presented, and the NPY elements above in its space, at their offsets in what its stream inflates to: `…/preamble` at `(0, p)`, `…/header` at `(p, n)` and `…/data` at `(p + n, B)`. Any other has the form `{"transform":"deflate"}` and nothing in its space |
| `entries/<i>/data` | value | `bytes[cs]` | any other member, when `cs > 0`, opaque |
| `gaps/<offset>` | gap | | bytes no other element claims: a stored member's bytes after its header when it is not presented, and after its data; data descriptors; and the bytes after a `.npy` file's data |

A parser reads the preambles, the headers, and the ZIP structures and names, a member's local file
name included.
