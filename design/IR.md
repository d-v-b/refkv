# refkv's IR

This document describes refkv's intermediate representation (IR), the structure a format's parser
builds of a source and the projections read. It is internal: no output holds the IR, which is free
to change while the outputs stay the same, and nothing here is part of a convention
([design/ARCHITECTURE.md §6](ARCHITECTURE.md#6-open-questions), questions 1–2, record why). A
convention's hierarchy references the source's bytes instead
([conventions §8](../spec/conventions.md#8-the-sources-bytes)), and refkv reads the IR of an
archive's source again, when it is wanted, by parsing those bytes. The plugin API exposes the IR
to layout plugins ([spec/layout.md](../spec/layout.md)), under no promise of stability.

The core checks every IR it finishes (`rust/refkv-core/src/ir/check.rs`) against the invariants of [§1](#1-elements)
and [§4](#4-store-irs), so the leaves of every IR partition its source; `rust/refkv-core/tests/partition.rs` rebuilds
every fixture from its IR's leaves, byte for byte. Each format's elements, its **source model**,
are in `formats/<p>/source-model.md` and its JSON Schema `rust/refkv-core/src/formats/<m>/schema.json`.

Until refkv#459 step 2d (2026-11-29), every output held its source's IR as a table and a JSON
view under `refkv_source` (the "IR mirror"), and this model was [conventions §8](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#8-the-ir-mirror), which also gave the table's
encoding, its canonical form and the view.

## 1. Elements

An element has a **kind**: `0` struct (a container), `1` value (a field, of
a declared type, [§3](#3-types)), `2` data (a decodable unit: a tile, a frame, a
subblock's pixels, with a form, [§2](#2-forms-and-recipes)), `3` derived (bytes that exist only
after a transform, such as a deflated record, with a form that names the
transform and may give their `size`), `4` alias (a second name for an
element already described, its **target**; it claims no bytes), `5` gap
(bytes no other element claims) or `6` object (an object of a store, a source
of its own, only in a store's IR: [§4](#4-store-irs)). It has a **parent** (every element but the
root, which is element 0), a **name** and an optional **name index** (the
element's full name is the name followed by the index in decimal, so
`tags/` with index 256 is `tags/256`), a **type** (values), a **space** (0:
its extent is in the source; `d`: in the derived bytes of element `d`), and
an **extent** (start, length; length 0: none). An element's **path** is the
full names of its ancestors below the root and its own, joined by `/`; the
root's path is `""`.

**The root.** Element 0, the **root**, is a struct with the name `""`, no
name index, space 0 and the extent `(0, Z)`, `Z` the source's size:
its path, `""`, denotes the whole source, as `""` is the whole document in
JSON Pointer (RFC 6901) and the root node in Zarr. The root is not a run.
Its extent states the range the leaves partition; it claims nothing itself,
since a struct is not a leaf, so coverage and injectivity (below) concern
the leaves alone and are unchanged by it. (When `Z` is 0 the root's length
is 0, so it has no extent.) The empty path is an IR path only: archive keys
stay non-empty ([spec/refkv.md §2.1](../spec/refkv.md#21-keys)).

**Names.** Every element but the root has a full name that is not empty.
Among the children of one element (each member of a run being one child),
no full name equals another's, and none equals another's followed by `/`
and more characters (so `tags/256` and `tags/256~1` may be siblings, but
not `a` and `a/0`). Hence every element's path is its own, and no element
but the root has the path `""`: two elements with one path would have, at
the first depth where their chains from the root differ, two siblings
(ancestors, or the elements themselves) whose full names are equal or one
of which continues the other with `/`. A path
therefore names one element. A format whose names come from the source (a chunk's name, a record's
key, an XML tag), which may be empty, repeat, or hold `/`, names those
elements so that this holds; [ND2's source model](../formats/nd2/source-model.md) gives one
rule for that, which any format may adopt.

These rules are those of every file profile's IR (a `.SAFE.zip` included), and of any
format added later, without restating them. A format's source model
(`formats/<p>/source-model.md`) lists its elements by their paths below the root.

The **leaves** are the elements of kinds 1, 2, 3 and 5 with a length, in
space 0. The invariants: **coverage**, the leaves' extents partition
`[0, size)` of the source (they cover it and none overlap); **injectivity**,
no byte is claimed by two leaves (two names for the same bytes are an alias
and its target); every parent precedes its children; every alias's target
chain ends at an element that is not an alias, within 64 steps; for each
derived element whose form is a JSON object with a member `size`, the leaves
in its space partition `[0, size)` of its derived bytes; and the root and
the names are as above.

A **run** is an element whose subtree stands for `count` copies of itself
(its **members**): member `j` has every extent of the subtree shifted by
`j × stride` and the run's root's name index increased by `j`. A run's
leaves are its members' leaves. The leaves of one member lie within `stride`
bytes, from the first one's start to the last one's end, so that no two
members' leaves overlap. Runs do not nest. A run holds no derived element,
no alias and no element in a derived space: its members copy member 0's
elements into space 0, and copy no alias's target. A parser may fold its IR
into runs.

The checker (`check::finish`) names every gap it adds `gaps/`, with the gap's offset as its name
index (`gaps/<offset>`; in a store's IR, the offset in the gap's object; in a derived space, the
offset in its derived bytes). A gap that repeats inside each member of a run is named
`gaps/<offset>/`, `<offset>` the first one's, with the name indexes 0, 1, … for the members it
repeats in.

**Limits.** While it parses, refkv rejects a source whose IR holds more than
`N = 2^22 + floor(Z / 4)` elements as the parser stores them (a run counted once, the derived
spaces and the gaps it adds included), with the message `budget: more than N IR records (limit
"records")`, and one whose elements, every run expanded, are more than `M = 2^30 + Z`, with that
message or `budget: more than M IR elements (limit "elements")` (`ir::record_limit`, `ir::Budget`);
a caller may set either limit in place of its default
([spec/zarrify.md §1.10](../spec/zarrify.md#110-limits)). (A source can describe more
than one element per four bytes, as a TIFF of many small IFDs does, so `floor(Z / 4)` alone does
not admit every source.)

## 2. Forms and recipes

A form is a JSON object: for a data element, `recipe` and, as its format
gives them, `geometry` (the format's description of the unit, such as its shape
and data type) and `codec` (a SAFE tile part has no `geometry`, and a FITS
table's rows and heap have no `codec`), each in the source's own terms: never
an output's data type, codec or other metadata, which are a projection's
([spec/stored-array.md §1](../spec/stored-array.md#1-stored-arrays);
`python/tests/test_ir_has_no_zarr.py` checks every fixture); for a derived element,
`transform` and, when known, `size`, with `skip` for `nd2-lv-zlib` (the bytes
of the element before its zlib stream), and, for a `deflate` element whose
space holds values, `prefix`: the number of bytes, from the start of what its
stream inflates to, that hold them (a deflated `.npz` member's preamble and
header, [NumPy's source model](../formats/npy/source-model.md)), a value of the source
alone, never of how much of the stream a parser read; for an object of a store described in
place, `{"bytes":"source"}` ([§4](#4-store-irs)).
A **recipe** is the bytes of the unit as a list of parts: `["src", o, n]`,
the `n` bytes (`null`: up to the element's end) at offset `o` from the
element's start; `["shared", k]`, the IR's shared byte string `k` (a JPEG header many tiles share, which the
hierarchy makes a data source, [spec/zarrify.md §1.2](../spec/zarrify.md#12-input)); and
`["rows", o, s, n, c]`, `c` runs of `n` bytes each, the first at offset `o`
from the element's start and each `s` bytes after the one before, the bytes
between them not being part of the unit (an ND2 frame's padded rows,
[ND2's source model](../formats/nd2/source-model.md)). The hierarchy's chunks are
references built from recipes, except ND2's, which its profile builds from the
frame's layout ([nd2.md §7.3](../formats/nd2/spec.md#73-frames)).

## 3. Types

A value's type is a string of this grammar, and its value is its bytes
decoded by it:

```
type  = base ["[" n {"," n} "]"]
base  = ["<" | ">"] num | "ascii" | "cstr" | "bytes" | "utf16" | "guid" | "{" field {"," field} "}"
num   = "u1" | "i1" | "u2" | "i2" | "u4" | "i4" | "u8" | "i8" | "f4" | "f8"
field = name ":" type
```

`<` and `>` are little- and big-endian (default little); `[n, m]` makes an
array (row-major) of a number or record type, and gives the length of
`ascii`, `cstr`, `bytes` and `utf16`. `ascii[n]` is text (UTF-8 when valid,
else its bytes); `cstr[n]` is the text up to the first NUL, or, when bytes
after it are not all NUL, the record `{text, after}`; `bytes[n]` and
`utf16[n]` are bytes; `guid` is 16 bytes, written
`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx` from a little-endian u32, two u16
and eight bytes; a record is its fields in order. The types `xml` and
`xml:<runtype>` are the UTF-8 text of an XML attribute value (in a derived
space).

## 4. Store IRs

A store input ([spec/zarrify.md §1.4](../spec/zarrify.md#14-store-inputs)) is
a set of objects named by keys. Its IR, a **store IR**, has many sources: each
object of the store is one. A file read as a store
([spec/zarrify.md §1.8](../spec/zarrify.md#18-files-read-as-stores)) has a store IR too,
even when it is the only object: the objects are the files its profile read,
which are then the store's listing. Sections [§1](#1-elements) to
[§3](#3-types) hold for a store IR with the changes this section gives. An IR without objects, a
**file IR**, is the special case of one source, source 0: this section changes nothing in it.

**Objects and directories.** An element of kind `6` is an **object**: one
object of the store, and a source of its own. Its extent is `(0, s)`, where `s`
is the object's listed size (no extent when `s` is 0), in space 0. The extents
in space 0 of its descendants are ranges of that object's bytes, so an element
names its source by the object it is in, its nearest ancestor of kind 6.
Objects do not nest, and an object is not a run. The root is the store's root
directory: a struct named `""` with no name index, in space 0, with no extent
(in place of [§1](#1-elements)'s `(0, Z)`). Every other element outside every object is a
**directory**: a struct with no extent, in space 0, that is not a run, one per
directory of the store
([spec/zarrify.md §1.4](../spec/zarrify.md#14-store-inputs)). An object's parent
is the root or a directory. The path of an object or a directory is its key:
the full name of each is its key's segment, by the rule below. So the tree is
the listing: the paths of the objects are the store's keys, and the lengths of
their extents its sizes. A key the listing does not have (a chunk an array
does not store) has no element. The keys a store reader ignores
([spec/zarrify.md §1.4](../spec/zarrify.md#14-store-inputs)) are not objects:
the output records them ([conventions §8](../spec/conventions.md#8-the-sources-bytes)).

**Names.** A key segment `t` has the name and name index:

- when `t` holds no `~` and is not the key of an object that is also a
  directory's (S3 allows the keys `a` and `a/b` together): let `d` be the digits
  that end `t` (as many as there are). When there are none, the name is `t`, with
  no index. Otherwise the leading zeros of `d` but its last digit stay in the name:
  the index is the value of the rest of `d`, and the name is `t` without that rest.
  When that value is 2^64 − 1 or more, the name is `t`, with no index;
- otherwise the name is `t` with `%`, `/` and `~` written `%25`, `%2F` and `%7E`,
  then `~`, and the index 0, or 1 for an object whose key is also a directory's.

So `0` is (`""`, 0), `a.12` is (`a.`, 12), `007` is (`00`, 7), `.zarray` is
(`.zarray`, none), `c~d` is (`c%7Ed~`, 0), and the object `a` beside the directory
`a` is (`a~`, 1). A full name without `~` is its segment; one with `~` is a
segment the escape gives back. Siblings' full names are therefore distinct, and
hold no `/`: [§1](#1-elements)'s rules for names hold. The rule makes the chunk keys of one
array siblings of one name with consecutive indexes (`0`, `1`, … in a nested
directory, `3.0`, `3.1`, … after a `.`), which a parser may fold into runs.

**Held, referenced and empty objects.** An object that has children and a
length is **held**: the leaves among its descendants partition `[0, s)` of its bytes, as
the leaves of a file IR partition its source ([§1](#1-elements)'s coverage and injectivity,
for each object), and the IR holds its bytes. A store's documents (an N5 `attributes.json`, a Zarr
`.zarray`, `.zgroup` or `.zattrs`, a SAFE product's metadata) are held. An object with a
length and no children is **referenced**: it is a leaf, which claims its whole
source; the IR holds nothing of it. An
object whose size is 0 is **empty**: no element in it has a length.

**Described in place.** A held object's bytes are kept in the IR, which suits documents, read
whole and small. An object that a format reads
in ranges (a SAFE band file: its boxes, main header and tile-part headers,
a few kilobytes of a file of up to 160 MB) can be described without being
held: an object that has children and whose form ([§2](#2-forms-and-recipes))
is `{"bytes":"source"}` is **described in place**. Its leaves partition
`[0, s)` of its bytes, as a held object's do, but the IR does not hold its
bytes: they are its own source's. A held object is
then an object with children and a length that is not described in place.

The invariants of [§1](#1-elements) then become, for a store IR: the elements outside every object
are the root and the directories above; each object's leaves (a referenced
object being its one leaf) partition `[0, s)` of that object, every member of a
run inside it included; and the objects number `o`.
A checker MAY check them at once on **virtual offsets**: byte `x` of object `j`
at `b_j + x`, where `b_j` is the sum of the sizes of the objects before `j` in id
order. The leaves then partition `[0, Z)`, as a file's do, once each leaf is
checked to end within its object.

**Limits.** A store IR has at most 2^24 objects (`budget: more than 16777216 objects (limit
"objects")`), its
distinct names total at most 2^24 UTF-8 bytes, and while it parses refkv allows a store `N = 2^22
+ floor(Z / 4) + 4 × o` records as the parser stores them (`budget: more than N IR records (limit
"records")`) and `M = 2^30 + floor(Z / 4) + 4 × o` elements with every run expanded (`budget: more
than M IR elements (limit "elements")`), `Z` the objects' total size (`ir::store_record_limit`).

**Producers.** A producer lists the store
([spec/zarrify.md §1.5](../spec/zarrify.md#15-listing-a-store)), builds the
directories and objects from the listing, then reads the objects its format
names, whole, in as few rounds as the format's structure allows: a round is the
documents whose keys the listing and the documents read so far name (every
`.zarray`, `.zgroup` and `.zattrs` of a Zarr v2 store is one round), read
concurrently, each read once. A held object is an object it read whole.
