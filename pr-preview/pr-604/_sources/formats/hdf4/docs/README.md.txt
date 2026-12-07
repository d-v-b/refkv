# HDF4 and HDF-EOS2

refkv turns a file into a Zarr hierarchy by writing a small archive of
references to the file's bytes, without copying the data
([overview](../../../docs/zarrify/README.md)). This page is about HDF4 files, HDF-EOS2 files
among them.

## Who this is for

HDF4 is the format of NASA's EOS-era archives: MODIS, SeaWiFS, AIRS, CALIPSO,
CERES, MISR and AMSR-E products, petabytes of them, many as HDF-EOS2 (HDF4
with ODL text that defines grids and swaths). The HDF4 library has no reader
in the browser and none over HTTP, so a user downloads each granule whole;
NASA's Hyrax serves some through DMR++ sidecars, and kerchunk and VirtualiZarr
have experimental readers with known bugs (floats read with the wrong byte
order, datasets outside Vgroups missed, data in linked blocks not referenced).

refkv reads the HDF4 file layer itself (descriptors, Vgroups, Vdatas,
special elements) and writes an archive in which every scientific dataset is
a Zarr array, its chunks byte ranges of the file, and every Vgroup the writer
made a group, so that xarray opens a MODIS grid's fields as variables with
their dimension names and attributes.

## What you get

A Zarr v3 hierarchy of the file's scientific datasets (the SD interface's,
which most products use):

- **Groups** are the writer's Vgroups (MODIS's `GRID` Vgroups, SeaWiFS's
  `Per Scan Data`), nested as in the file, with their attributes. The SD
  interface's own Vgroups are bookkeeping, not groups; a dataset in no Vgroup
  is at the root. A Vgroup or dataset reached twice is presented once and
  linked from the other place in the source metadata.
- **Datasets** are arrays of `int8` to `uint32`, `float32` and `float64`, big-
  or little-endian by the file's number type. Their chunks are:
  - plain data cut into chunks of at most 1 MiB along the slowest axis;
  - data deflated whole, one chunk with `numcodecs.zlib`;
  - chunked data, HDF4's own chunks, plain or deflated (MODIS land products);
  - data in linked blocks, each chunk the ranges of its blocks.

  An unlimited dimension's length is its record count, and a dataset or chunk
  never written reads as its fill value: the chunked header's, the
  `_FillValue`, or netCDF's default, as the HDF4 library reads it.
- **Datasets of text** (`char8`) are arrays of strings, `null_terminated_bytes`
  of the last axis's length, as netCDF reads a `char` variable: xarray and
  NumPy read them as `S<n>` strings, trailing spaces kept.
- **Tables** (the writer's Vdatas) are arrays of one `struct` per record, as
  refkv presents a FITS binary table: numbers, numbers of several values as
  nested structs, and text as `null_terminated_bytes`; a table of fields not
  interlaced is a group of an array per field. MO36's `Calibration` table is a
  record of three integers, six floats and three texts.
- **Dimension names** are the SD interface's dimensions (`fakeDim<n>` where the
  writer named none), and a dimension scale is its coordinate variable, an
  array of the dimension's name.
- **Attributes** of the file, the groups and the datasets are Zarr attributes,
  as xarray reads netCDF attributes: text to its first NUL, numbers exactly.
  HDF-EOS2's `StructMetadata.0`, `CoreMetadata.0` and `ArchiveMetadata.0` are
  kept whole and verbatim.
- **Source metadata:** each node's `refkv_zarrified.hdf4` holds its Vgroup's
  ref and class, or a dataset's number type, storage, chunk shape and
  compression, and each attribute's type and count. A group lists what it
  does not present, each with the reason; the archive references the whole file
  at `refkv_source/file`, so anything else is read from the file itself.

**What is not presented yet**, and recorded instead: SZIP and the other codecs
(RLE, N-bit, skipping Huffman, JPEG); external elements; raster images and
annotations; files the older DFSD interface wrote, which have no SD dataset;
tables of the oldest Vdata headers (version 2), and of fields of two byte
orders. [formats/hdf4/spec.md §8.4](../../../formats/hdf4/spec.md#84-what-is-not-presented)
lists them, and design/plans/hdf4.md ([#326](https://github.com/d-v-b/refkv/pull/326)) the
order of the work.

## Source metadata

The root keeps the library version that wrote the file; each group its Vgroup's ref and class, each
attribute's type and count, the members the walk reached again, and those it does not present, with
the reason. Each dataset's array keeps its refs, number type, storage, chunk shape and compression,
and each table its ref, class, fields and record count ([hdf4 §8](../spec.md#8-source-metadata)).

## Try it

[example.py](example.py) zarrifies a MODIS surface reflectance tile from
GDAL's server, opens its grid's fields with xarray, and plots the red band.
Its dependencies are in its header (PEP 723), so it runs on its own, with
refkv from PyPI:

```bash
uv run formats/hdf4/docs/example.py
```

The same tile with the CLI:

```bash
uv run refkv zarrify https://download.osgeo.org/gdal/data/hdf4/MOD09A1.A2010041.h06v03.005.2010051001103.hdf mod09a1.vzip
```

```
{"format": "hdf4", "groups": 3, "arrays": 13, "unpresented": {}, "chunks": 975, "descriptors": 2333, "rounds": 32, "chunk_entries": 975, ...}
```

It read 1.9 MB of the 4.7 MB file in 32 rounds; the archive is 320 KB. Its
13 fields are in the group of the grid's `Data Fields` Vgroup:

```python
import xarray as xr
import refkv.zarr

ds = xr.open_zarr(refkv.zarr.open("mod09a1.vzip"), group="MOD_Grid_500m_Surface_Reflectance/Data Fields",
                  consolidated=False, zarr_format=3)
print(ds["sur_refl_b01"])
```

## Viewing

The demo does not show HDF4 files yet. The arrays are not images
(no OME-NGFF metadata): open them with xarray or zarr-python.

## Supported and not supported

Supported:

- Files of any number of descriptor blocks; special elements of linked blocks,
  compression and chunking, nested as files nest them (a chunk table in linked
  blocks, a compressed stream in linked blocks, a linked element whose first
  block is empty).
- The SD interface's datasets, written or not, with an unlimited dimension or
  not, of the numeric number types, big- and little-endian, and of text.
- Vdata tables of the writer's classes, interlaced or not, plain or in linked
  blocks, with their attributes.

Rejected:

- Files whose structure does not read: descriptor blocks past the end of the
  file or in a loop, elements past the end, two descriptors of one tag and
  ref, a special element of an unknown code, link tables in a loop, a chunk
  outside its dataset's grid, a compressed stream held in a special element other than linked
  blocks.
- An input past a budget of the profile's, refused with `BudgetExceeded` naming its limit
  (`hdf4.<name>`), which a caller raises to read the input in full: the budgets and their defaults
  are the source model's `budgets` and `limits`
  ([rust/refkv-core/src/formats/hdf4/schema.json](../../../rust/refkv-core/src/formats/hdf4/schema.json)),
  and [hdf4 §9.3](../spec.md#93-checks) says what each bounds
  ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)).

[formats/hdf4/spec.md §9.3](../../../formats/hdf4/spec.md#93-checks) has
the messages.

## Performance

- Zarrifying reads the descriptor blocks first, 64 KiB at a time, which in
  MODIS files holds several blocks; then every header in one round; then the
  link tables, attribute and chunk table records and chunk headers they name.
  A file of 100 to 700 descriptors takes 2 to 4 rounds; MOD09A1, of 146
  descriptor blocks spread through the file, 32.
- The data is never read. Reading a plain dataset's chunk is one range request
  of at most 1 MiB; a chunked dataset's, HDF4's chunk as stored.
- The archive has one entry per chunk: 975 for the tile above.

## How it's verified

`formats/hdf4/tests/test_hdf4.py` zarrifies the synthetic files of
[formats/hdf4/fixtures/](../fixtures/) (written with pyhdf and, where pyhdf
has no wrapper, the HDF4 library itself, by
[the generator](../generators/write_fixtures.py)) and
compares every dataset and table with what the HDF4 library reads through pyhdf:
values, shape, dimension names, fields and attributes. It also checks that the output
references the file whole. `compare.py` checks that the Python and browser outputs are equivalent on those files and on
the public files of [corpus.txt](../conformance/corpus.txt). The Rust tests check that every
fixture's IR partitions the file (its leaves rebuild it byte for byte,
[rust/refkv-core/tests/partition.rs](../../../rust/refkv-core/tests/partition.rs)) and parse
thousands of corrupted copies without a panic.

- Convention and profile: [formats/hdf4/spec.md](../../../formats/hdf4/spec.md)
- Rust core: [rust/refkv-core/src/formats/hdf4/](../../../rust/refkv-core/src/formats/hdf4/), the projection [rust/refkv-core/src/formats/hdf4/project.rs](../../../rust/refkv-core/src/formats/hdf4/project.rs)
- Fixtures: [formats/hdf4/fixtures/](../fixtures/)
- Design: design/plans/hdf4.md ([#326](https://github.com/d-v-b/refkv/pull/326))
