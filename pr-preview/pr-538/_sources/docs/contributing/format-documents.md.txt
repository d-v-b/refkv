# Format documents

Each format's specification, `formats/<p>/spec.md`, follows the grammar of this page, which held
the shared rules of every document before `spec/conventions.md` was factored into the documents
(d-v-b/refkv#459, step 2d). A document states every rule its format's output follows, and nothing
it does not follow, so that it reads alone: a tagged version of it is read on GitHub as raw
Markdown, with nothing included from another file.

## 1. Parts

A format's document has three parts.

- **Part 1** is the format's convention: the Zarr layout, which Part 2 cites as "the convention
  §n". It begins with the section **Layout** ([§5](#5-layout-tables)) and the declaration ([§2](#2-declaration)).
- **Part 2** is the format's profile ([spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles)):
  how refkv reads the source, which inputs it rejects, and how each chunk references the source.
- **Part 3** is the convention's general rules: those of the rules every convention may follow
  (attributes, arrays, images, units, source metadata as JSON, source values as arrays, the
  source's bytes, dataset layouts, coded streams) that this format's output follows, each written
  for this format alone. They belong to the convention, and come last so that the format's own
  rules come first.

The document is numbered on its own, Part 2 after Part 1 and Part 3 after Part 2, and other
documents cite it by name. A dataset layout's document is a convention alone:
its general rules are its Part 2.

## 2. Declaration

A format's convention starts with its declaration, its section 1, which shows its convention
metadata object (CMO) at the version its header states, and the CMO's type and the rules of its
versions ([spec/zarrify.md, Profiles](../../spec/zarrify.md#profiles), **Conventions and versions**).
Its section 1 also states the CMO's type, `ConventionMetadata`, which is the convention's own and so
not repeated in Part 3; its table is written from the registry (`tools/tables.py`, the block
`cmo-type`). Unless the
declaration says otherwise:

- the root declares the convention with `"profile": "<p>"`, the convention's version as `version`,
  and the input's URL as `source.url` (a file's URL; a store's, ending in `/`; or, for a file read
  as a store, the named file's object URL), with a file input's size as `source.size`;
- `refkv_source` declares it too when it has source metadata.

The declaration names what is the format's own: the root's source metadata, the member `"<p>"`,
when the root has any, the other nodes that declare the convention, and the other arrays that
have no attributes. A dataset layout's declaration is its own section **Dataset layouts**'s: its
group's `source` is the file's `url` alone, with no `size`.

## 3. The source's bytes

Every format's hierarchy references the source's bytes, as its section **The source's bytes** says,
and its entries table has the rows of that section it can have: a file format's,
`refkv_source/file`; a store's, or a file read as a store's, `refkv_source/objects/<k>`. A format's
convention says nothing else of how its parser reads the source: refkv's IR, and each format's
model of the source in it, are internal ([design/IR.md](../../design/IR.md)). Part 2 may still
describe the parser's **description** of the source, which its projection, and a layout plugin
through `refkv.build` ([spec/layout.md](../../spec/layout.md)), read, in terms of that model, linking
the format's source model, `formats/<p>/source-model.md`: the convention's output is what Part 1 and
Part 3 state, however the description gives it, and the description changes with the parser,
under no version.

## 4. Equivalence

Hierarchies of one source are compared entry for entry, `refkv_source` included
([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)).

## 5. Layout tables

A format's document describes the hierarchy its convention specifies in tables, so that a
reader can model every node and attribute the convention writes as a record type from the
tables alone. The prose stays the definition of what a table cannot hold: an algorithm, a
rationale, an example.

**The entries table.** Part 1 has, before its section 1 (after any paragraphs that introduce
it), the section **Layout**, unnumbered, whose anchor is `#layout` and whose table has one row per entry, or family of entries,
of the hierarchy, root first, with these columns:

| column | holds |
|---|---|
| prefix | the entry's key below the hierarchy's root. `<name>` is a placeholder, defined in a table of placeholders after the entries table, for one key segment unless its definition says it stands for several; `*` is any one segment and `**` any number of segments. An attribute's prefix is its document's key followed by `#` and the JSON Pointer (RFC 6901) of the member in the document, `zarr.json#/attributes/ome` |
| type | `group` or `array` (a node's `zarr.json`), `attribute` (a member of a node's attributes, or a member of one), `chunk` (a chunk's key, or a shard's), `object` (an entry that references a file or a store's object whole: `refkv_source/file`, under `refkv_source/objects/`, or at a key the format's convention gives) or `subtree` (a family of entries another table lists) |
| structure | a link to what defines the entry: for a node, its document's type; for an attribute, the member's type; for a chunk, its bytes' composition; for a subtree, its table. A constant is written as it is |
| description | what the entry is, when it is present, and the section of the prose that defines it |

Every entry the format writes matches exactly one row of type `group`, `array`, `chunk`,
`object` or `subtree`. The references to the source's bytes are the rows of the document's
section **The source's bytes** that the format can have; a collection's entries are its section
**Images**'s table, when it has collections.

**Type tables.** A structured value (a node's document, an attribute, an object of the
source metadata) is defined once, by a **type table**: a line naming the type in bold,
`**`Name`**`, preceded by the anchor `<a id="type-<name>"></a>` (`<name>` the name in lower
case), then a table of its members:

| column | holds |
|---|---|
| member | the member's name; `"<p>"` and other placeholders for a name the value column gives; a description in words for a family of members (one per field of the header) |
| type | a JSON type (`string`, `integer`, `number`, `boolean`, `null`, `object`, `array of T`, `object of T` for an object whose members are all `T`), a type of the document's section **Source metadata as JSON** (`Integer`, `Float`, `Text`, `Name`, `Base64`), or a link to another type table; `A or B` for either |
| presence | `required` or `optional`: an optional member's condition is in its value |
| value | the member's meaning and constraints: a constant, the values it may take, its order |

The members are in the order the producer writes them, which the reader need not keep (the
document's section **Source metadata as JSON**). A format's own types are named with its own
prefix (`Nifti…`). The types conventions share (`ArrayDocument`, `GroupDocument`,
`Declaration`, `RootProperty`, `Integer`, ...) keep their names in every document that has them, which states
each one it uses in its Part 3 (`ConventionMetadata` in its section 1), so that the document reads alone; the
types of [spec/zarrify.md](../../spec/zarrify.md) (`Range`, `Shard`, `ShardedArray`) are linked there.
A type that is a shared one but for some members (an array's `ArrayDocument`) lists those
members only, and says so. A shared type's anchor (`type-arraydocument`) is the same in every document that states it,
so another document links the section that holds it (`tiff.md#9-arrays`), not the anchor: the
documentation site resolves an anchor that several documents have only within its own document. A type table stands where the prose defines the type, in place of
a list of its members.

**Chunk tables.** A chunk is a reference to the source's bytes, or bytes that the archive
holds ([spec/zarrify.md §1.1](../../spec/zarrify.md#11-output-and-equivalence)). A chunk type lists the
ranges of the reference, in order, with these columns:

| column | holds |
|---|---|
| part | what the range holds |
| range | a source range `(i, offset, length)` of source `i` as [spec/zarrify.md](../../spec/zarrify.md)'s [`Range`](../../spec/zarrify.md#type-range) numbers it, a literal range, a range of a data source, or `bytes`, when the chunk is a bytes entry |
| presence | `required` or `optional`: an optional range's condition is in its value |
| value | its offset and length, or its bytes, and their constraints |

A shard's composition is [spec/zarrify.md §2.1](../../spec/zarrify.md#21-virtual-shards)'s
[`Shard`](../../spec/zarrify.md#type-shard), of the inner chunks a format's chunk type gives.

**Unions and tuples.** A type that is one of several forms is a table with the columns
`form` and `when`, one row per form. A JSON array whose elements differ by position is a table
with the columns `element`, `type` and `value`, one row per position.

**Binary layouts.** Bytes whose structure a type gives (a chunk's header, a record of the
source) are a table with the columns `part`, `encoding` and `value`, its rows in the order of
the bytes, as a coded stream's `StreamChunk` ([mp3.md](../../formats/mp3/spec.md)).

**Placeholders and other lists.** A table of placeholders has the columns `placeholder` and
`value`. A list whose items share the same parts (a code's meanings, the members of an
object) is a table, one row per item and one column per part.
