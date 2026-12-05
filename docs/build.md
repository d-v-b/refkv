# Building an output from the IR

`refkv.build` gives a Python caller the tools refkv's own outputs are built with, so that an output
refkv does not write (one TIFF made of several, an OME-Zarr 0.6 image) can be built from what refkv
read, and checked as refkv checks its own. It is the first step of the design in
[d-v-b/refkv#278](https://github.com/d-v-b/refkv/pull/278) (design/proposals/profile-plugins.md there): reading an input,
values that name the bytes they read, and `seal`, which checks an output and makes it a store. A
format's description, its plan and the routines that build on them come in later steps. One part of
the description is there already: the IR describes each array the source stores
([spec/stored-array.md](../spec/stored-array.md)), as `p.ir.stored_arrays()` and `p.ir.chunk_map()`
give them. Both are in the IR's terms (elements, members, places). `p.manifest()` gives the map's
rows in the sources' terms ([spec/stored-array.md §4.3](../spec/stored-array.md#43-the-manifest)):
one Arrow row per unit, with its array's path, coordinates, origin and shape, the codecs that decode
it, and its bytes as ranges of objects by key. `p.object_source(key)` gives a key's index in
`p.sources`. `p.arrays()` ([§4.4](../spec/stored-array.md#44-the-arrays-table)) is its companion:
one row per stored array, units or none, with its shape, axes, grid, fill value (the format's
default, bytes, or a range of an object or of a stream it decodes), element size, stored type, and its object's key and name in the source's terms; it
joins to the manifest on (`path`, `array_index`). pyarrow (`pa.table`), polars (`pl.DataFrame`, not
`pl.from_arrow`) and DuckDB read both; [manifest-audit.md](manifest-audit.md) audits inputs with the
manifest.

## Reading an input

`refkv.build.read(location)` reads a file or a store as `zarrify` does, with the same sniffing,
files beside it, pins, reader policy and object stores, and returns a `Parsed`. It parses and
stops: it makes no output, and reads nothing that only an output needs. Its keywords `url`, `policy`,
`registry`, `checksums`, `scope`, `chunking` and `limits` are `zarrify`'s options of the same names, and
`max_bytes`, its own, is described below. The pipeline holds a call's options as one `Options`
([refkv.pipeline.options](../python/src/refkv/pipeline/options.py)), with their defaults.

A `Parsed` holds the input open until it is closed: a local file, and any file read beside it, stays
mapped, so that the built-in output can still be made of it (`project`, below). Use it as a context
manager, `with read(...) as p:` or `async with await read_async(...) as p:`, or call `p.close()`.
One that is collected unclosed releases the input then, with a `ResourceWarning`. A closed `Parsed`
keeps its IR, its sources' sizes and pins, and the values made of it, so it can still be sealed
without checksums.

```python
from refkv.build import read

with read("image.tif") as p:
    p.profile, p.version        # "tiff", 0
    p.ir                        # the IR (refkv.ir.Ir): at, index, children, value, raw, ...
    p.sources                   # the sources it read, each with its size as found
```

The IR's elements become values through the `Parsed`:

- `p.reference(i)`: element `i`'s bytes as refkv's profile reads them, its recipe applied (a JPEG
  tile's tables spliced in);
- `p.span(i)`: its own bytes, as one `Ref`;
- `p.unit(u)`: the bytes of a unit of a stored array, a row of the chunk map (`p.ir.units(k)`,
  below), as its chain decodes them: its ranges, or its element's bytes in the member of a run it
  names, its recipe applied, or a range of them;
- `p.bytes(i)`, `p.bytes((source, offset, length))`: the bytes themselves, from the IR where the
  parser kept them and otherwise read from the source, several together, within `max_bytes`
  (64 MiB by default); an element in a derived space (inside a gzip stream, say) gives the
  inflated bytes the parser kept, or raises where it kept none, or kept a decoded value
  (`p.ir.value(i)`) instead; a range of no source of the input, or a negative one, is a
  `KeyError`, and one past its source a `ValueError`. It blocks: call it from a thread, not
  from refkv's own event loop;
- `p.members(i)`, `p.form(i)`, `p.element_at(source, offset)`, `p.source_of(i)` and `p.gaps()`.

A structure refkv's model of the format does not interpret is still an element, whose typed value
(`p.ir.value(i)`) and bytes a caller decodes itself.

`refkv.build.read_source(archive)` reads again the source an archive refkv wrote was made from,
and returns its `Parsed`: an archive holds what its convention presents and references the
source's bytes ([conventions §8](../spec/conventions.md#8-the-sources-bytes)), so anything else
(an unpresented TIFF tag, a DICOM attribute too large for the root) is read from the source this
way. It finds the file where the archive's `refkv_source/file` references it, or the store at the
root's `source.url`, each resolved against the archive's own place, and raises
`refkv.errors.ResolutionError` when a file's size is no longer the one the root records.

## Values

A value is a sequence of parts, each naming what it reads, so that the source table is numbered
only when the output is sealed:

| part | reads |
|---|---|
| `Ref(parsed, source, offset, length)` | bytes of one of an input's sources |
| `Shared(data)` | a byte string many references share, made a data source |
| `Data(data, offset, length)` | a range of a data source of the caller's own |
| `Zeros(n)` | zero bytes, of the zero data source |
| `Literal(data)` | bytes in the reference itself |
| `Copy(ref)` | bytes to be copied into the output, filled with `parsed.bytes` |

`cut(value, start, stop)` and `concat(*values, merge=False)` make new values; `fits(value)` gives
why `seal` might refuse a value's payload (more than `MAX_PAYLOAD`, 65519 bytes, whatever its
sources are numbered, with the checksums its inputs were read with), or None.

`Array` is a Zarr v3 array (shape, data type, chunk shape, codecs, chunks by coordinates, fill
value, dimension names, attributes, chunk key encoding), and `array.entries(to=...)` its entries;
a fill value left None is the data type's zero. `Written` is an output's entries
with their placement: `at_open`, the bytes entries placed explicitly (True, read at open by a vzip
reader; False, kept for later; any other follows refkv's default, a Zarr document read at open), and
`stored`, those kept uncompressed. It merges with `|` and `|=`, keeping placements.

## Sealing

`refkv.build.seal(written, inputs, *, policy=None, registry=None, info=None)` checks an output and
returns a `refkv.ReferenceStore`, read under `policy` and `registry` (the inputs' by default) with
`info` as its own:

- the source table is numbered by first use over the references in key order, the url sources
  first, then the data sources;
- every key is one the archive holds, every `Ref` lies within its source as `read` found it,
  every payload is at most 65519 bytes (with checksums, when the inputs were read with them, each
  counted at its largest, 6 bytes, so that whether an output is sealed never depends on its
  bytes);
- the inputs go together: one reader policy and registry, all read with checksums or none, and a
  file read twice with the same pins;
- the store's reader policy allows it: its url sources (rules 1 to 3), and no more sources or
  format-entry bytes than the policy's limits.

How many reads or bytes one value takes is not `seal`'s to check: it is each reader's own limit
(`max_reads` and `max_get_bytes`, [spec/refkv.md §6.7](../spec/refkv.md#67-reader-policy) rule 5), which a reader of a trusted store may
raise. A value that needs more than a reader allows fails that `get`, and only that one.

A failure is a `SealError`, whose `code` (one of `CODES`) says which rule. The numbering and the
checks of keys, ranges and payloads are the core's (`refkv._core.seal`), the same function
every output of a core run passes through, from Python, the CLI or the browser (every output of
`zarrify` but the DICOM store form's); `seal` adds what
only Python knows: the caller's objects, the inputs, the policy's URL rules, the placements and
the archive. A layout plugin's output is sealed the same way
([docs/layout-plugins.md](layout-plugins.md)): `refkv.build.apply(plan(layout), [p])` is what
`zarrify(..., layout=layout)` does with the input once it is parsed. Without a plugin, `zarrify`
seals what refkv's own layout writes (`refkv.layouts.convention`), the output the core sealed as it
projected it (or a store form's, which joins its files' outputs): `seal(output, [])` makes that the
store as it is, with none of the checks above but the policy's URL rules (`check_sources`, which
`zarrify` leaves to `save_vzip`).

`refkv.build.project(p)` is the output `zarrify` writes for the input, as values:
`seal(project(p).written, [p])` reads what `zarrify` writes. `read` did not make it: the first
`project(p)` does, from the parse `p` keeps, and reads then what the built-in output alone needs
(an edge chunk it copies, a chunk its `omero` windows sample). So `p` must still be open the
first time; the output is kept, and a later `project(p)` builds on it, after `p` is closed too.
`project` blocks, and `project_async` is the same on a caller's event loop.

What `project` returns (a `Projected`) is refkv's own output to build on: `written`, every entry
with its placement; `keys()`, `nodes()`, `document(key)`, `attributes(path)` (without refkv's
declarations) and `source_metadata(path)`; `array(path)`, an array as an `Array`, and
`array_entries(path)`, its document and chunk entries; `entries(prefix)`, the entries below a
prefix as a `Written`; and `elements(path)`, the IR elements each chunk of an array reads. It is
one projection of the input, and nothing else in `refkv.build` needs it.

## Arrays as the source stores them

The IR describes each array the source stores (`p.ir.stored_arrays()`), and the units it holds
(`p.ir.units(k)`, the chunk map's rows of the array at position `k`), each of whose bytes
`p.unit(u)` gives. `stored_array` is the plainest
projection of one: a Zarr array with the description's shape and grid, a chunk for each unit, its
bytes referenced where they lie.

```python
from refkv.build import Written, read, seal, stored_array

with read("weights.npz") as p:
    described = p.ir.stored_arrays().arrays
    position = {a.element: k for k, a in enumerate(described)}
    out = Written({"zarr.json": b'{"zarr_format":3,"node_type":"group","attributes":{}}'})
    for entry in p.description["arrays"]:          # what the NumPy parser found
        k = position[entry["stored"]]
        if "deflate" in entry or described[k].grid is None:
            continue                               # see below
        path = entry["path"]
        if not path or "/" in path or path in (".", "..", "zarr.json", "refkv_source") or path.startswith("__"):
            continue                               # not a node name: see below
        out |= stored_array(p, k).entries(to=path)
    store = seal(out, [p])
```

Where a description gives the element's stored type, `stored_array` presents it as the Zarr data
type refkv's convention does (`p.ir.presented_type(k)`), with its byte order, and takes the fill
value from the description's grid: a number or truth value the source gives, else the type's
zero, which is also what it takes where the source's fill is one the IR cannot express (the
description's declarations hold it); a nonzero fill of another type, or a fill that is not one
element's bytes, it refuses unless the caller passes `fill_value`. Where a description has no
stored type, or one the convention presents no data type
of, the caller gives the data type, its byte order and the fill value: what the source declares,
which a profile's routine reads (`npy_array_type` for an NPY header, `stored_array(p, k,
t["data_type"], endian=t["endian"], ...)`). Nothing here asks for refkv's own output. A description may hold an
array whose path is not one an output can hold, which refkv's own output leaves out: one at
`refkv_source`, where `source(p)` (below) puts the references to the input's bytes, and one whose
path is not a Zarr node name (empty, `.` or `..`, holding a `/`, starting with `__`, or
`zarr.json`), as a NumPy archive's member may be named. A projection checks a path before it
writes an array there, as the example does: `seal` does not check it. `p.description` is
the profile's description of the input, where its parser returns one, and None where it does not
yet. Each profile that returns one specifies it in its own document, in the section of Part 2
titled "The description" (`formats/<profile>/spec.md`), and
`python/tests/test_description_documented.py` checks that every such profile has that section.
The documentation site lists them when it is built:

<!-- profiles:descriptions -->
The list is rendered from each profile's document when the documentation site is built: see it on
[the site](https://d-v-b.github.io/refkv/docs/build.html#arrays-as-the-source-stores-them).
<!-- /profiles -->

`stored_array` raises `ValueError` for an array it cannot write so: one whose storage the IR does not model (a description with no grid, such as a
NumPy `a<n>` array's, which the profile still presents from its header), whose elements are not
whole bytes, whose units are encoded with a codec `zarr_codecs` has no Zarr codec after `bytes`
for (it translates the codecs numcodecs decodes, and a Zarr store's own codecs that take bytes;
not a Zarr filter, nor HDF5's own framings), or whose units lie in a
derived space: a deflated `.npz` member's data is a range of what its stream inflates to, which no
range of the file holds. For such an array a caller references the stream itself,
`p.encoded(p.ir.space(entry["stored"]))`, and writes the codecs that decode it (`gzip_member` and
`gzip_codecs`, below).

## The pieces of refkv's own output

What refkv's own projections share is public too, each routine the binding of the function they
call, so that a caller's output can keep any piece of refkv's convention without restating it:

| routine | gives |
|---|---|
| `grid(span, shape, item_size, limit=)` | contiguous values cut into chunks as [conventions §7](../spec/conventions.md#7-source-values-as-arrays) cuts them: the chunk shape, and each chunk's range of `span`, an edge chunk padded with `Zeros`, or a `Copy` where the padded reference would not fit |
| `filled(value)` | a value with a `Copy` as its bytes, read through the input; any other value as it is |
| `gzip_member(stream, crc32=, size=)` | a raw deflate stream (a ZIP member's) framed as the gzip member the `gzip` codec reads, the stream referenced where it lies |
| `source(parsed)` | the references to the input's bytes under `refkv_source` ([conventions §8](../spec/conventions.md#8-the-sources-bytes)), with their placement: a file's at `refkv_source/file`; a store's (or a file read as one's) objects that are not empty under `refkv_source/objects/`, and `refkv_source/zarr.json` with the keys of its empty objects and those its listing ignored, when there are any. refkv's own output leaves out the objects its other entries reference whole (a store's chunk objects), and an output that keeps those references may too |
| the routines of a format's convention | each format's routines are its package's `routines` module, `refkv.formats.<m>.routines` (`refkv.formats.hdf5.routines` has `hdf5_hierarchy` and the class it returns, `Hdf5Hierarchy`), and those of a convention formats share a module of `refkv.routines` named for it (`refkv.routines.ome` has `ome_image`, the OME-Zarr image of an input of the TIFF family or IMS; `refkv.routines.coding` the coding routines formats share, and `NoCodec`); their docstrings say what they give, each made from the parser's description by the function refkv's own projection calls. `refkv.routines` and `refkv.build` export them too, by the names their modules export, found by discovery; import them from their module where a type checker should see their types, since through `refkv.build` they are found at run time |
| `declaration(parsed, path, own=, attributes=, url=)` | a node's attributes with refkv's convention declared ([conventions §2](../spec/conventions.md#2-attributes)): at the root, the profile, its version and the source, by `url` (the input's by default) |

```python
from refkv.build import Array, Written, declaration, filled, grid, read, seal, source
from refkv.layouts.hierarchy import group

with read("volume.npy") as p:
    span = p.span(p.ir.index("data"))                      # the range that holds the values
    chunk_shape, chunks = grid(span, [512, 512, 300], 2, limit=1 << 20)
    array = Array([512, 512, 300], "uint16", chunk_shape, [{"name": "bytes", "configuration": {"endian": "little"}}],
                  {coords: filled(v) for coords, v in chunks.items()})
    out = Written({"zarr.json": group(declaration(p, own=p.description["own"]))})
    out |= array.entries(to="array")
    out |= source(p)
    store = seal(out, [p])
```

A declaration is a claim: an output that keeps it says its subtree follows refkv's convention.
`seal` does not check that; `refkv.layouts.hierarchy.check` does, against the input's
references to its bytes (`source`) and against refkv's own outputs the caller gives it as `bases`: it never runs refkv's
projection itself.

`python/tests/test_rebuild_npy.py` is the test of these tools: a NumPy projection written with
them, and with `npy_array_type` and `gzip_codecs`, writes what `zarrify` writes for every NumPy
fixture, with the same source table, references to the source's bytes, declarations and placement, and without ever
asking for refkv's own output.

## A TIFF made of several

The tests (`python/tests/test_build.py`, `stack`) build one classic TIFF of the pages of several
files from their IRs alone: each page's tags are copied from the IR's bytes (`ir.value` of a tag's
entry, `p.bytes` of its value), the strip and tile tables rewritten, and the strips referenced as
`Ref`s; the new header and IFDs are one `Data` part. Until the TIFF profile's plan lands, `read`
still refuses a file its image layout refuses, such as a stack of pages with neither OME-XML nor
an ImageJ description.
