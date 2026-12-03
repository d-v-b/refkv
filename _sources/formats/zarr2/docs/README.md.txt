# Zarr v2

refkv presents a chunked array store as a Zarr v3 hierarchy by writing a
small archive whose chunk entries point at the store's own objects, without
copying them ([overview](../../../docs/zarrify/README.md)). This page is about Zarr v2
hierarchies.

## Who this is for

A large share of the world's Zarr data is Zarr v2: xarray and dask
pipelines, napari and CellMap datasets, and OpenOrganelle's newer releases in
the `janelia-cosem-datasets` S3 bucket. Tools built for Zarr v3, and readers
that expect Zarr v3 metadata, cannot use it directly, and rewriting the
metadata in place is not possible on a bucket you do not own.

refkv lists the store, reads its `.zgroup`, `.zarray` and `.zattrs`
documents, and writes an archive with a Zarr v3 `zarr.json` for every group
and array. Each chunk entry references the existing chunk object under the
same key, through Zarr v3's `v2` chunk key encoding, so nothing is copied or
re-encoded.

## What you get

A Zarr v3 hierarchy with a node at the path of every Zarr v2 group and
array.

- **Arrays:** the same shape, chunks and data type (`bool`, `int8` to
  `int64`, `uint8` to `uint64`, `float16`, `float32`, `float64`, `complex64`,
  `complex128`, date-times and timedeltas, fixed-length Unicode, structures,
  either byte order; `|O` strings with `vlen-utf8` as `string`; `|S<n>` and
  `|V<n>` as `uint8` with a last axis of `n`, as
  [NPY's](../../../formats/npy/spec.md#3-data-types) are); `fill_value`
  carried over (`null` becomes the type's zero).
- **Codecs:** `transpose` for `order: "F"`, the filters (`vlen-utf8`,
  `numcodecs.fixedscaleoffset`, `numcodecs.quantize`), `bytes` with the byte order, then the
  compressor: `numcodecs.zlib` (for `zlib`), `gzip`, `zstd`, `blosc` (any of blosc's
  internal compressors, including `lz4`), `numcodecs.lz4`, `numcodecs.bz2` or `numcodecs.lzma`.
- **Chunk keys:** the `v2` encoding with the array's own separator (`.` or
  `/`), so the keys are unchanged.
- **Attributes:** each node's `.zattrs`, whole and unchanged, under
  `refkv_zarrified.zarr2.attributes` on the node, including OME-NGFF 0.4
  metadata of groups below the store's root and xarray's
  `_ARRAY_DIMENSIONS` (Zarr v2 has no dimension names). They are not mixed
  into the node's own attributes, so they cannot collide with Zarr v3
  conventions or be read as OME-NGFF 0.5. Members of `.zgroup` or `.zarray`
  that the `zarr.json` does not reproduce are under
  `refkv_zarrified.zarr2.metadata`.
- **Other objects:** any object of the store that is neither a document nor
  a chunk (a README, `.zmetadata`) is kept whole, referenced in place, under
  `refkv_source/objects/`.

A store whose **root** declares OME-NGFF 0.4 is migrated to OME-Zarr 0.5
instead; see [ome-zarr](../../ome-zarr/docs/README.md).

## Source metadata

Each node keeps its own attributes and the layout members its `zarr.json` does not reproduce, as
`{"attributes": ..., "metadata": ...}`. The node documents the profile reads, and every other object
that no chunk accounts for, are referenced whole under `refkv_source/objects/`. The format's
document says it in full ([zarr2 §4](../spec.md#4-source-metadata)).

## Try it

[example.py](example.py) zarrifies a public store and plots it with matplotlib. Its
dependencies are in its header (PEP 723), so it runs on its own, with refkv from PyPI:

```bash
uv run formats/zarr2/docs/example.py
```

OpenOrganelle's HeLa-2 FIB-SEM at its lowest resolution, one array of 24
blosc chunks (CC BY 4.0), from
[corpus.txt](../conformance/corpus.txt). Note
the trailing `/`:

```bash
uv run refkv zarrify https://janelia-cosem-datasets.s3.amazonaws.com/jrc_hela-2/jrc_hela-2.zarr/recon-1/em/fibsem-uint8/s5/ s5.vzip
```

```
{"format": "zarr2", "groups": 0, "arrays": 1, "chunks": 24, "emptyChunks": 0, "objects": 25, "otherObjects": 0, "listingRequests": 1}
```

This took about 1 s and wrote a 3.6 KB archive, at spec/zarrify.md revision 16
([overview](../../../docs/zarrify/README.md#formats)). (`otherObjects`, the objects kept under
`refkv_source/objects/`, is new since then; it is 0 here, as the store's 25
objects are its `.zarray` and 24 chunks.) The store's root is an
array, so open it as one:

```python
import zarr
import refkv.zarr

a = zarr.open_array(refkv.zarr.open("s5.vzip"), mode="r")
print(a.shape, a.dtype, a.chunks)
print(a.metadata.chunk_key_encoding, a.metadata.codecs)
print(a[100, 25, 180:188])
```

```
(199, 50, 375) uint8 (64, 64, 64)
V2ChunkKeyEncoding(separator='/') (BytesCodec(endian=None), BloscCodec(_tunable_attrs=set(), typesize=1, cname='lz4', clevel=5, shuffle='shuffle', blocksize=0))
[139 139 141 138 140 140 140 139]
```

zarr-python's own Zarr v2 reader gives the same values from the store.

**In the browser.** Not on the live demo yet: it zarrifies only TIFF,
NDPI and ND2. A local build of the demo (see the [overview](../../../docs/zarrify/README.md))
zarrifies this store, but its page shows only OME-Zarr images, so for a
bare array it reports `not an OME-Zarr multiscale image`; the service
worker still serves the Zarr v3 store, and `node js/conformance/zarrify.ts
<url> out.vzip` writes the archive with the browser code. A store that lists
more than 100000 objects fails in the browser with HTTP 507.

## Viewing

The Neuroglancer fork (<https://github.com/d-v-b/neuroglancer>, branch `vzip`)
reads the `v2` chunk key encoding and the `transpose`, `bytes`, `gzip`,
`zstd` and `blosc` codecs (and `zlib`, which archives named before d-v-b/refkv#90, but not
yet `numcodecs.zlib`), and `uint8` to `uint32`, `int8` to
`int32`, `uint64` and `float32` data. It has no `bool`, `float16`, `int64`
or `float64` data type, so arrays of those types cannot be shown there. The
demo page needs an OME-Zarr image; groups with OME-NGFF 0.4 metadata below
the root keep it only under `refkv_zarrified`, where an OME-NGFF reader does
not look, so they are not shown as images. (A store whose root is OME-NGFF
0.4 is migrated instead: see [ome-zarr](../../ome-zarr/docs/README.md).)

## Supported and not supported

Supported:

- Zarr v2 groups and arrays of 0 to 32 dimensions, C or F order, `.` or `/`
  separators, on any S3-compatible host that answers `ListObjectsV2`
  anonymously, or in a local directory (with `--url`; in Python, by its path or `file:` URL alone).
- `zlib`, `gzip`, `zstd`, `blosc`, `lz4`, `bz2` and `lzma` compressors, or none, and the filters
  `vlen-utf8`, `fixedscaleoffset` and `quantize`.

Left out: an array this profile cannot present (other filters, such as `delta`; other compressors;
pickled `|O` arrays; long doubles; fill values the data type cannot hold, such as a `|S15` fill
of mixed bytes), when the store's root is a group. The rest of the hierarchy is written, the
reason is under `refkv_zarrified.zarr2.not_presented` on the root, and the array's chunks are
kept, referenced in place, under `refkv_source/objects/`.

Rejected:

- A store whose root is an array that cannot be presented, for the same reasons.
- A group's own documents that are not valid.
- A group and an array at the same path.
- A node at `refkv_source` or below it, where refkv keeps the store's source metadata.
- A store URL whose server has no listing operation (a plain web server).

Notes:

- **The URL must end in `/`.** Without it, the URL is read as a single file
  and fails (HTTP 404).
- **Virtual-hosted and path-style URLs both work**
  (`https://janelia-cosem-datasets.s3.amazonaws.com/...` and
  `https://s3.amazonaws.com/janelia-cosem-datasets/...`); see the
  [N5 page](../../n5/docs/README.md#supported-and-not-supported) for the rule.
- Consolidated metadata (`.zmetadata`) is never read: nodes come from the
  listing, so stale consolidated metadata cannot change the output. It is
  kept, like any other object, under `refkv_source/objects/`.

## Performance

- **Listing:** S3 returns 1000 keys per request, sequentially. An
  OpenOrganelle N5 level of 382288 chunks took 328 s, almost all listing,
  and gave a 43.7 MB archive
  ([REVISIONS.md](https://github.com/d-v-b/refkv/blob/history/zarrify-revisions/spec/history/virtualize/REVISIONS.md), revision
  12).
- **Many small groups cost one request per document.** The `.zgroup`,
  `.zarray` and `.zattrs` documents are read concurrently, 16 requests at a
  time by default (`--workers N` in Python, `concurrency` in the browser),
  holding at most 64 MiB of documents ahead. At revision 16, when they were
  read one at a time, OpenOrganelle's `labels/groundtruth/crop155/` (65
  groups, 384 arrays, 22484 objects) took 4.4 minutes with only 23 listing
  requests, and gave a 3.3 MB archive; it has not been measured since.
- **The archive grows with the number of chunks:** one `url` source and one
  entry per chunk. Zarrify the arrays or groups you need.
- **The browser stops at 100000 listed objects** (HTTP 507).
- Reading a chunk is one GET of one chunk object.

## What the Neuroglancer fork shows

zarr-python reads every array above. The [fork](https://github.com/d-v-b/neuroglancer) has fewer
data types and decoders, so some arrays are in the archive and are not shown:

| in the array | the fork |
|---|---|
| `numcodecs.lz4`, `numcodecs.quantize` | decoded |
| `numcodecs.fixedscaleoffset` | decoded; a `float64` array is shown as `float32`, rounded to nearest |
| `numcodecs.bz2`, `numcodecs.lzma` | not shown: no decoder in the browser bundle |
| `vlen-utf8` (`string`) | not shown: no data type for strings |
| `\|S<n>`, `\|V<n>` | shown as `uint8`, with the bytes as an axis |
| `complex64`, `complex128`, `numpy.datetime64`, `numpy.timedelta64`, `fixed_length_utf32`, `struct` | not shown: no such data type |

## How it's verified

[formats/zarr2/tests/test_zarr2.py](../tests/test_zarr2.py) zarrifies every accepted
synthetic Zarr v2 store in [formats/zarr2/fixtures/](../fixtures/) and compares every array,
read through `python/src/refkv` and zarr-python, with zarr-python's own Zarr v2 reader
([zarr2_reading.py](../tests/zarr2_reading.py)), and reads every object of the store back
through the archive byte for byte; each store to reject is rejected
([python/tests/ir/test_rejects.py](../../../python/tests/ir/test_rejects.py), from
[rejects.json](../conformance/rejects.json)).
`compare.py` checks that the Python and browser outputs are equivalent on
those stores and on the 6 OpenOrganelle stores of
[corpus.txt](../conformance/corpus.txt).

- Profile: [formats/zarr2/spec.md](../../../formats/zarr2/spec.md#part-2-the-profile)
- Rust core: [rust/refkv-core/src/formats/zarr2/mod.rs](../../../rust/refkv-core/src/formats/zarr2/mod.rs) (the parser) and
  [rust/refkv-core/src/formats/zarr2/project.rs](../../../rust/refkv-core/src/formats/zarr2/project.rs) (the projection)
- Python host: [python/src/refkv/host/runs.py](../../../python/src/refkv/host/runs.py); browser host:
  [js/src/zarrify/ir/store.ts](../../../js/src/zarrify/ir/store.ts)
- Frozen reference: [conformance/zarrify/reference/refkv_reference/zarr2/](../../../conformance/zarrify/reference/refkv_reference/zarr2/)
  and [conformance/zarrify/reference/ts/zarr2/](../../../conformance/zarrify/reference/ts/zarr2/)
- Fixtures: [formats/zarr2/fixtures/](../fixtures/)
