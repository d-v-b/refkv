# HDF5 and NWB

refkv turns an image file into a Zarr hierarchy by writing a small archive of
references to the file's bytes, without copying the data
([overview](../../../docs/zarrify/README.md)). This page is about HDF5 files, and NWB files
(Neurodata Without Borders 2.x) first among them.

## Who this is for

NWB is the standard format of neurophysiology: the DANDI Archive holds
hundreds of terabytes of it, in HDF5 files from a few hundred kilobytes
(spike times and a trials table) to tens of gigabytes (raw electrophysiology
and two-photon movies). Reading one over HTTP through h5py makes a request for
every pointer of the file's metadata, and a file of thousands of objects can
take minutes before the first value; converting it to Zarr copies it. LINDI,
kerchunk and VirtualiZarr reference HDF5 chunks already, through h5py and
libhdf5, without a specification, and each copies the file's strings into its
reference file.

refkv reads the HDF5 structure itself, in rounds of requests that fetch
every structure a round needs at once, and writes an archive in which every
group is a Zarr group and every dataset a Zarr array at the same path, its
chunks byte ranges of the file. The attributes, links and object references
are in the form hdmf-zarr 0.14 writes and reads, so pynwb's `NWBZarrIO`
opens a zarrified NWB file as an NWB file. Any other HDF5 file (a netCDF-4
file, an instrument's output) gets the same hierarchy; an Imaris file is
the [IMS profile](../../ims/docs/README.md)'s. A netCDF-4 file's variables have their
dimension names and its coordinate variables are arrays, so xarray opens the
hierarchy with its dimensions and coordinates. xarray's Zarr backend keeps no
attribute's float32, so a scaled variable may decode as float64 where it
decodes as float32 from the file.

## What you get

A Zarr v3 hierarchy that mirrors the file's:

- **Groups** are groups, with the HDF5 attributes as Zarr attributes. Soft
  links and second hard links are `_LINKS` (`[{"name", "source", "path"}]`),
  as hdmf-zarr writes them; an object reachable by several paths is
  presented once, at the first path in the order of the links' names.
- **Datasets** are arrays: integers, floats, h5py's `bool`, enumerations
  (their base integers), packed compounds as the `struct` data type, and
  fixed-length strings as bytes with a trailing axis. Their chunks are:
  - contiguous data cut into chunks of at most 1 MiB along the slowest axis;
  - compact data, one range in the object header;
  - chunked data, HDF5's own chunks, with `numcodecs.zlib` for deflate and
    `numcodecs.shuffle` for shuffle. A chunk of more than 2 GiB, which HDF5 allows, is past a
    reader's default bytes per `get` ([refkv §6.7](../../../spec/refkv.md#67-reader-policy) rule 5): raise `max_get_bytes` to read it.
- **Variable-length strings** are `string` arrays with the `vlen-utf8`
  codec, each chunk a list of byte ranges of the file's global heap behind
  literal lengths: no string is copied.
- **Object references** are `string` arrays of paths with
  `_DTYPE: "object_reference"`, and reference attributes are
  `{"_REFERENCE": {"source": ".", "path": ...}}`: NWB's
  `DynamicTableRegion`s, `VectorIndex` targets, electrode groups and
  `.specloc`.
- **Compounds with string or reference members** (an NWB trials table's
  `timeseries` column) are `struct` arrays whose strings and paths are
  fixed-length UTF-32, written into the archive, as hdmf-zarr writes them.
- **`/specifications`**, the NWB schema an NWB file caches, is kept as its
  scalar string arrays, which `NWBZarrIO` loads.
- **Source metadata:** each node's `refkv_zarrified.hdf5` holds its object
  header's address, each dataset's HDF5 datatype, layout, chunk index,
  filters and fill value, and each attribute's HDF5 datatype. A group lists
  the children and attributes it does not present, each with the reason;
  the archive references the whole file at `refkv_source/file`, so
  anything else is read from the file itself.

**What is not presented**, and recorded instead: region references, opaque,
time, array and sequence datatypes, compounds with gaps, filters other than
deflate, shuffle, Fletcher32, LZF, Blosc, zstd, LZ4 and bitshuffle (Szip, N-bit and scale-offset among them), chunks skipped by shuffle or bitshuffle, virtual datasets, datasets in
external files, and external links (not followed).
[formats/hdf5/spec.md §7.4](../../../formats/hdf5/spec.md#74-what-is-not-presented)
lists them.

## Source metadata

Each group keeps its address, each attribute's HDF5 datatype, its external links, and the children
and attributes it does not present, with the reason. Each dataset's array keeps its address,
datatype, layout, chunk index, filters and fill value bytes
([hdf5 §7](../spec.md#7-source-metadata)).

## Try it

[example.py](example.py) zarrifies an NWB file of the DANDI Archive, opens it with
`NWBZarrIO`, and plots eight ROIs' traces. Its dependencies are in its header
(PEP 723), so it runs on its own, with refkv from PyPI:

```bash
uv run formats/hdf5/docs/example.py
```

Dandiset 000054, a two-photon session (NWB 2.9.0, 81 MB, every dataset
contiguous), from [corpus.txt](../conformance/corpus.txt):

```bash
uv run refkv zarrify https://dandiarchive.s3.amazonaws.com/blobs/5ca/ea3/5caea343-caf7-4914-aa51-6379f9524c3b ophys.vzip
```

```
{"format": "hdf5", "objects": 135, "groups": 50, "arrays": 85, "unpresented": {}, "strings": 46, "references": 0, "links": {"soft": 6, "hard": 0, "external": 0}, "chunks": 0, "nwb": {"version": "2.9.0", "namespaces": {"core": ["2.9.0"], "hdmf-common": ["1.8.0"], "hdmf-experimental": ["0.5.0"]}}, "rounds": 27, ...}
```

Zarrifying took 9 seconds and read 390 KB of the file in 136 requests and
27 rounds; the archive is 210 KB. Read it as NWB:

```python
from hdmf_zarr.nwb import NWBZarrIO
import refkv.zarr

with NWBZarrIO(refkv.zarr.open("ophys.vzip"), "r") as io:
    nwb = io.read()
    series = nwb.processing["ophys"]["dF"]["dF"]
    print(nwb.session_description, series.data.shape, series.rate)
    print(series.data[:3, :4])
```

```
Preprocessed 2P and VR Data (22769, 161) 15.4609
[[0.11049788 0.3076745  0.13088487 0.07162745]
 [0.08992036 0.28434584 0.12397016 0.07158256]
 [0.0556308  0.24342182 0.1132441  0.07255694]]
```

These are the values `NWBHDF5IO` reads from the file; the three rows came from
one chunk under 1 MiB (1518 rows of 161 float32), one range request.

**At scale.** An IBL raw electrophysiology file of 51 GB (dandiset 000409:
176 objects, 10,367 chunks) zarrifies in 28 rounds; an Allen Brain
Observatory file of 9,125 objects, of dandiset 000728, whose metadata h5py
over HTTP did not finish reading in four minutes, in 28 rounds as well.

**Float attributes.** A float attribute is a float value
([formats/hdf5/spec.md §6](../../../formats/hdf5/spec.md#6-attributes)),
Zarr v3's fill value encoding, so a NaN or an infinity is a string, such as
`"NaN"`, which a reader decodes by the datatype the node's source metadata
records. `refkv.zarr` does: it serves each float attribute as the float, the
literal `NaN` that zarr-python and hdmf-zarr write, and a string attribute
`"NaN"` as the string. The Allen Brain Observatory files of dandiset 000728,
whose stimulus movies have a `rate` of NaN, open in `NWBZarrIO` so. A reader
that does not decode them gives the strings, which pynwb refuses.

## Supported and not supported

Supported:

- Superblocks 0 to 3; old (symbol table) and new (compact and dense) groups,
  soft links in either; compact and dense attributes; every chunk index
  (version 1 and 2 B-trees, single chunk, implicit, fixed array, extensible
  array).
- Contiguous, compact and chunked layouts, unallocated storage and chunks
  (the fill value), nonzero fill values.
- The data types above, both byte orders.

Rejected:

- External files that are not there, or that do not hold what a dataset's
  slots say, leave the link or dataset recorded rather than rejected.
- Offsets or lengths of other than 8 bytes, a base address other than where
  the superblock is.
- Structures that do not read: truncated files, chunks outside the file, a
  string that names no global heap object or one of another length.
- An input past a budget of the profile's, refused with `BudgetExceeded` naming its limit
  (`hdf5.<name>`), which a caller raises to read the input in full: the budgets and their defaults
  are the source model's `budgets` and `limits`
  ([rust/refkv-core/src/formats/hdf5/schema.json](../../../rust/refkv-core/src/formats/hdf5/schema.json)),
  and [hdf5 §8.3](../spec.md#83-checks) says what each bounds
  ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)).

## Performance

- Zarrifying reads the metadata in rounds, each fetching every structure the
  last one named: about 25 to 30 rounds for an NWB file whatever its size,
  plus the pointers of its string and reference datasets.
- Reading a contiguous dataset's chunk is one range request of at most
  1 MiB; a chunked dataset's, HDF5's chunk as stored.
- The archive has one entry per chunk: 158 for the file above, 25,654 for an
  Allen probe file whose LFP is chunked one channel at a time.

## How it's verified

`formats/hdf5/tests/test_hdf5.py` zarrifies the synthetic HDF5 and NWB files of
[formats/hdf5/fixtures/](../fixtures/) (written with h5py, h5netcdf and
pynwb by
[the generator](../generators/write_fixtures.py)) and
compares every dataset with h5py's values, every reference with h5py's
dereferenced objects, and each NWB file read by `NWBZarrIO` with the same
file read by `NWBHDF5IO`. The Rust tests check that every fixture's IR
partitions the file (its leaves rebuild it byte for byte,
[rust/refkv-core/tests/partition.rs](../../../rust/refkv-core/tests/partition.rs)); `test_zarrify_conventions.py` checks that the browser
implementation's output is the same. The public files of
[corpus.txt](../conformance/corpus.txt) were checked
against h5py the same way.

- Convention and profile: [formats/hdf5/spec.md](../../../formats/hdf5/spec.md)
- Rust core: [rust/refkv-core/src/formats/hdf5/](../../../rust/refkv-core/src/formats/hdf5/) (the reader, the walk, the datatypes, the profile), the projection [rust/refkv-core/src/formats/hdf5/project.rs](../../../rust/refkv-core/src/formats/hdf5/project.rs)
- Fixtures: [formats/hdf5/fixtures/](../fixtures/)
- Design: [design/plans/nwb.md](../../../design/plans/nwb.md)
