# Trial log: a netCDF3 layout without refkv's own layout

Started 2026-12-03 09:45 CET, branch `trial/netcdf3-peer` from 43370377c, by an agent (Claude Code,
Opus 5.5). The trial asks whether a Zarr layout other than refkv's can be written for a format from what
the parser gives (the IR, the stored arrays and their units, the description). Its subject is
[python/src/refkv/formats/netcdf3/virtualizarr.py](python/src/refkv/formats/netcdf3/virtualizarr.py),
the netCDF3 writer of the layout `refkv.virtualizarr`. This branch is never merged, and this log does
not judge the trial.

## The old writer

`netcdf3_hierarchy(parsed)` made every node, document, chunk and attribute: it calls
`_core.Netcdf3.hierarchy`, which runs the core's `project::netcdf3::hierarchy` (refkv's plan and build).
The writer then changed attributes and fill values on what came back.

The test of mark 1, `test_a_netcdf3_file_is_written_with_refkv_s_layout_refused`
([python/tests/test_layout_virtualizarr.py](python/tests/test_layout_virtualizarr.py)), was written before
the new writer and run on the old one: **10 failed of 10 inputs**, each at `netcdf3_hierarchy`. With
`_core.Netcdf3.hierarchy` alone refused, the old writer also fails (a script run once, on
`netcdf3_classic.nc`). What the test makes raise while the layout writes:

- in `refkv._core`: every function, and every public method of every class but `Ir` and the exceptions,
  found by listing the module, so `Netcdf3.hierarchy`, `Run.project`, `Run.begin_projection`,
  `grid_chunks`, `coding`, `SourceEntries.entries` and the others are all in it;
- in Python: `Parsed._output`, `Parsed._output_async`, the constructors of `_Hierarchy` and its direct
  subclasses, and `project`, `project_async` and `netcdf3_hierarchy` in every loaded module of refkv that
  holds them.

The test first asserts that four of them do raise (`view.hierarchy`, `netcdf3_hierarchy`, `project`,
`grid_chunks`), so it is not vacuous, then that the writer asked for none of them (each refusal is
listed, so one the writer caught would show) and that the output is the one written without them.
What `VirtualiZarr` writes is held to its parser by the parity test. The refusals are in place while the
layout writes, not while `read` runs (below).

## Each fact the writer needed, and where it came from

| fact | source |
|---|---|
| which stored array is a variable's | the stored arrays' `element` and `index`: the variable at position `k` is the array of index `k` of the `header` element ([netCDF3 spec, the description](formats/netcdf3/spec.md#77-the-description)), whose id is the description's `elements.header` |
| an array's shape, chunk grid, codecs | `stored_array`, from `parsed.ir.stored_arrays()` |
| a chunk's reference | `stored_array`, from `parsed.ir.units(k)`: a fixed-size variable's element, or a record's range of the `records` element |
| byte order | the writer's: the format is big-endian. The stored array gives `item_bits`, not the order; its `declarations` name the 4 bytes of the `nc_type`, which the writer does not read |
| the Zarr data type | the writer's table, by the description's `type` (`NC_*`) |
| node names | the description's variable `name`; which of them a node may have is the writer's decision |
| dimension names | the description's `dimensions[].name`, by the variable's `dimensions` |
| attributes | the description's `attributes`: `name`, `type`, `count`, `value` |
| `_FillValue` | the same; of an `NC_CHAR` variable, its `data` (the character's byte) |
| the default fill value of a type | **the writer's table**: netCDF-C's `NC_FILL_*`, a constant of the netCDF library |

The description's `shape`, `begin`, `vsize`, `record`, `recsize`, `records` and `numrecs` are not read.

The agent read `rust/refkv-core/src/formats/netcdf3/project.rs` and the old writer before writing the new one, so
where the writer's own decisions (the names and the `_FillValue`s left out, the first of a repeated name) equal
refkv's, they were not made independently. Existing tests, which compare with refkv's output where `NetCDF3Parser` fails, hold
the variables' names, the first of a repeated variable and four fill values to refkv's; no existing test does the
attributes.

## Each fact it could not get

Nothing was added to the IR, the stored arrays or the description. These were not there:

1. **A type's default fill value.** The file does not say it, so the parse does not hold it. The layout needs it
   only where `NetCDF3Parser` fails on a `_FillValue` (an existing test asks for refkv's value there). The same
   ten numbers are in `project::netcdf3::default_fill`: the table is a second copy of the netCDF library's
   constants. The agent had read both `default_fill` and [the spec's table](formats/netcdf3/spec.md#31-data-types)
   before writing it, so it cannot say that the table owes nothing to refkv's code. Its numbers equal
   netCDF4-python's `netCDF4.default_fillvals`, which come from `netcdf.h`.
   A reviewer may hold it to be refkv's layout under another name.
2. **Attribute values other than in refkv's spelling.** `value` is the convention's JSON
   ([attributes](formats/netcdf3/spec.md#5-attributes)): a NaN or an infinity is text, a NaN of another payload is
   hexadecimal, text that is not UTF-8 is `{"latin1": T}`, and trailing NULs are gone. `data` gives the bytes
   only of an attribute of one value. The writer decodes the floats with `hdf5_value`. The trailing NULs of text are not
   in `value`, though `count` says how many there were; `NetCDF3Parser` drops them too. The header element
   holds the bytes, but neither the description nor the IR says where in it an attribute's values lie.
3. **A name's bytes past its first NUL.** The description gives a name to its first NUL byte, as netCDF-C reads
   it; `NetCDF3Parser` keeps the NULs. The old writer had the same difference.
4. **The units of an array past the IR's limits.** The descriptions and the chunk map have limits past which
   an array keeps no grid or units, or a source no descriptions
   ([in the IR](spec/stored-array.md#6-in-the-ir)). refkv's own layout does not depend on them; this
   writer refuses such a file (`Rejected`), which the old one wrote. No fixture reaches a limit. A reviewer
   reached it with one variable of rank 64 and 70,000 records of a byte each; rank 3 or less always fits.

## Each helper it calls, and why it is no layout code

Traced with `sys.setprofile` over every accepted netCDF3 fixture. The only calls into the core are `Ir`'s, its length and
its methods `extent`, `form`, `kind`, `object_bases`, `path`, `shared`, `space`, `stored_arrays`, `units`.

| helper | what it does |
|---|---|
| `refkv.build.stored_array` (`_lengths`, `_unit`, `zarr_codecs`) | a stored array as a Zarr array of its own units; Python over the IR |
| `Array.document`, `Array.grid`, `Array.entries`, `chunk_key` | the Zarr document and chunk keys of an `Array`; Python, what every plugin uses. It is a builder of Zarr documents, though not of refkv's: no declaration, no `refkv_source` |
| `Parsed.reference`, `span`, `source_of`; `cut`, `Value`, `Written` | references to the bytes of an element or a part of it, and the output's mapping |
| `dump` | `json.dumps`, compact |
| `hdf5_value` | decodes a float written as the HDF5 convention writes one: a value's decoding. Python |
| `_nonfinite`, `_fill_value_coded`, `_float32`, `_int_range`, `_node_name` (`layouts/virtualizarr/_common.py`) | encode a value as zarr-python or xarray does, the range of an integer type, whether a node may have a name; shared by the layout's writers. Python |

`_core.seal` runs after the layout returns, for any plugin's output.

## Each shared line

Lines changed outside netCDF3's own files, from `git diff --numstat` against the base:

| file | added | removed | why |
|---|---|---|---|
| `python/src/refkv/ir/__init__.py` | 5 | 2 | `Ir.stored_arrays()` keeps what it read. `stored_array` asks for it once per array, so a file of `n` variables parsed `n` descriptions `n` times: 1600 variables took 30.5 s to write (the old writer: 0.05 s), and 0.04 s with the lines |
| `python/src/refkv/layouts/virtualizarr/__init__.py` | 7 | 6 | the docstring said that every chunk reference is one of refkv's own output |
| `docs/layout-plugins.md` | 4 | 2 | the same, in the guide |
| `python/tests/test_layout_virtualizarr.py` | 77 | 8 | the test of mark 1 (and its imports); the assertion that a chunk reference is one of refkv's own output, not made for netCDF3; and `big` of `netcdf3_chunked.nc` is no longer allowed a chunk grid that differs from VirtualiZarr's |
| `python/src/refkv/pipeline/stored.py` | 3 | 1 | a source codec's configuration is a copy. Without it, and with `Ir.stored_arrays()` kept, a caller that changed one array's codecs changed another's (found by the review) |
| `python/tests/test_build_stored.py` | 9 | 0 | the test of that |

`Ir.units` scans the whole chunk map for each array, so its work is the product of the variables and the
map's rows. That was left as it is.

## Lines

The writer: 110 lines before, 92 of them not blank (the frozen file says 91), its docstring 24; after, 156
lines, 136 of them not blank, its docstring 47. `formats/netcdf3/tests/test_netcdf3_virtualizarr.py` is
new (108 lines).

## Does `read` run refkv's layout code

No. `read` calls `Run.defer_projection` before its first poll (`python/src/refkv/host/runs.py`), and the
core's `Run::read_copies` then returns before `layouts::reads`, which is what asks a convention to `admit` and for
its `reads`. Traced on `netcdf3_chunked.nc`, `read` calls `sniff`, `coding("input", …)` (how a location is read)
and `Run.defer_projection`, `poll`, `complete`, `description`, `ir`, `source`, `view`. `view` makes a
`_core.Netcdf3`, which holds the IR and the description and computes nothing until its `hierarchy()` is called.
A `zarrify` with this layout calls the same, then `Ir`'s methods, `seal` and the archive's writer.

## What the writer decided that looks neutral

These are not VirtualiZarr's to decide, and another layout of netCDF3 would decide them again:

- the type table: `NC_*` to a Zarr data type and byte order. `stored_array` takes both from its caller; NumPy's
  routine `npy_array_type` gives them for an NPY header, and netCDF3 has none;
- the netCDF default fill values;
- pairing a variable of the description with its stored array;
- an attribute's values as numbers and text, from `type` and `value`;
- what to do with a name no Zarr node can have, or a name that repeats (`_node_name` exists in the layout's
  `_common.py`, which is the layout's own).

## Differences from the old writer's output

Compared entry by entry over every accepted fixture, `attributes.nc` and `fills.nc`, in both values of
`nonfinite` (20 outputs): the same keys, documents and references, but for `big` of `netcdf3_chunked.nc`, one
chunk as in VirtualiZarr rather than refkv's two. Over 1452 generated files of one variable each (every
variable type and `_FillValue` type, with edge values), 48 differ, all of one kind: a float `_FillValue` of
exactly -2^63, or from 2^63 to 2^64, on an integer variable, which the old writer left out. It is now written
as the integer, as `NetCDF3Parser` writes it on a type that holds it (`NC_INT64` for -2^63, `NC_UINT64` for the
others); on the other types the parser fails.

xarray decodes an integer variable with any `_FillValue` as float, which loses digits of a 64-bit integer; in these
files it did not, as the old writer left the attribute out.

In the same files, where `NetCDF3Parser` succeeds and this writer differs from it, the old writer differed too:
a `_FillValue` of a fraction on an integer variable, which the parser cuts to an integer, and any
`_FillValue` on an `NC_CHAR` variable.

A fixed-size variable is one chunk whatever its size, as in VirtualiZarr. A reader's policy bounds what one
`get` reads (`max_get_bytes`, 2 GiB by default), so refkv's reader refuses a chunk of a larger variable
unless its policy is raised; refkv's own layout cuts such a variable into chunks of 1 MiB.

## Time

| when (CET) | what |
|---|---|
| 09:45 to 09:49 | reading, and the build |
| 09:50 | the netCDF3 cases on the old writer: 32 passed, 4 xfailed |
| 09:51 | the test of mark 1, failing on the old writer |
| 09:52 | the new writer: 42 passed, the same 4 xfailed |
| 09:55 | this log's first form |
| 09:56 | 64612a7cd, and its reviews |

## Reviews

roborev's review of 64612a7cd found nothing. A fresh agent given the diff found one serious problem and some
minor ones. What was done with each:

| finding | what was done |
|---|---|
| kept stored arrays let a change to one array's codecs change another's | fixed: the configuration is a copy, with a test |
| this log's count of lines, and its list of differences, were wrong | fixed |
| docstrings false or stale (the cut fraction, `copy`, `write`, the tests') | fixed |
| the rejected file, the large chunk and the NULs of a name were not in the module's docstring | added |
| the refusal test would miss a refusal the writer caught, and could leave one in a module it imports | fixed: refusals are listed, and the writers are imported first |
| the refusal test does not cover `read` | not changed: `read` was traced (above) |
| a variable named `refkv_source` is left out, though this layout writes no such node | not changed: a test asks that the arrays be those of refkv's default layout outside `refkv_source` |
| `if profile != "netcdf3"` names a format in a shared test | not changed: the frozen marks allow the assertion to go for netCDF3 alone |
| the writer takes 1.6 to 2.3 times as long as the old one on files of many records | not changed (200 variables of 2000 records: 1.63 s, and 1.03 s before, as that agent measured) |

The second round, another fresh agent on both commits, found nothing serious. What was done with its findings:

| finding | what was done |
|---|---|
| the module's docstring was false on `copy`, and left out `vsize`, dimensions of one name and a `_FillValue` of no value | fixed |
| this log said wrongly that the trailing NULs cannot be had, and left `Ir`'s length out of the core's calls | fixed |
| the test of the rejection did not reach an array without a grid | fixed |
| the guide did not say that a large variable's chunk may pass a reader's policy | added |
| `Ir.stored_arrays()` gives one object to every caller | said in its docstring |
| the refusal test's docstring said every method, where it refuses the public ones; a property gives the refusal itself, not called | the docstring is fixed. `poll`, `project`, `output` and `hierarchy` are methods, and refused |
| the `_FillValue`s now written make xarray decode the variable as float | said above |

The third round, a fresh agent on the second round's fixes alone, found nothing serious: wording, which was fixed.
roborev's reviews of b46a37357 and fb80d5a77 found nothing.

## CI

The one run, [47074131101](https://github.com/d-v-b/refkv/actions/runs/47074131101), on 9e70872b5: 26 of 32 jobs
passed, `outputs`, `fixture-compare` and `virtualizarr-parity` among them. The five pytest jobs failed on one test each,
`test_no_layer_imports_one_above_it` ([python/tests/test_layering.py](python/tests/test_layering.py)), and `ci-ok` with
them: the writer imported `stored_array` from `refkv.build`, a layer above the formats' modules. The agent had not run
that test. The next commit imports the same function from `refkv.pipeline.stored`, where it is defined. The agent was
to start CI once, so no run has checked that commit: the layering tests and the netCDF3 tests passed on it locally.
