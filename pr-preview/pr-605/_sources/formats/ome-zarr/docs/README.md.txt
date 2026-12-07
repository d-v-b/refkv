# OME-Zarr 0.4 to 0.5, in place

refkv presents a chunked array store as a Zarr v3 hierarchy by writing a
small archive whose chunk entries point at the store's own objects, without
copying them ([overview](../../../docs/zarrify/README.md)). This page is about migrating
OME-Zarr 0.4 data to OME-Zarr 0.5.

## Who this is for

Most published OME-Zarr is version 0.4 on Zarr v2: the IDR's OME-NGFF
samples on EMBL-EBI's S3, BioImage Archive submissions, and the
output of bioformats2raw and omero-zarr. OME-Zarr 0.5 moved to Zarr v3, and
newer tools and viewers increasingly expect it. Migrating means rewriting
every chunk's metadata path and, in practice, copying the data; for a public
dataset you do not own, it means a second copy.

Here the input is already Zarr, so this is format migration rather than
zarrification. refkv lists the 0.4 store, checks it against the parts of
OME-NGFF 0.4 that 0.5 also requires, and writes an archive that is the same
data as OME-Zarr 0.5: new `zarr.json` documents with the metadata rewritten
under `ome`, and every chunk referenced in place, unchanged. The archive is
a few hundred bytes per chunk.

## What you get

The hierarchy of the [Zarr v2 profile](../../zarr2/docs/README.md) (same groups,
arrays, chunks and codecs, with the `v2` chunk key encoding), with:

- **OME groups rewritten as 0.5:** images, labels, plates, wells and
  bioformats2raw collections get `"ome": {"version": "0.5", ...}` holding
  their `multiscales`, `omero`, `labels`, `image-label`, `plate`, `well`,
  `bioformats2raw.layout` and `series`, without the old per-object
  `version` members. Other attributes are kept under
  `refkv_zarrified["ome-zarr"].attributes` on the same node, with the
  Zarr v2 profile's other source metadata
  ([zarr2](../../zarr2/docs/README.md#what-you-get)).
- **`dimension_names`** on every image level, from the multiscale's axes, as
  0.5 requires.
- **Label images with one level too many** (omero-zarr gives each label one
  more level than its image) keep only as many levels as the image in their
  multiscale; the extra array stays in the hierarchy as a plain array.
- **OME-XML:** `OME/METADATA.ome.xml` of a bioformats2raw collection is kept,
  referenced in place.

## Source metadata

Each node keeps its own attributes (an OME group's only those that its `ome` does not give back) and
the layout members its `zarr.json` does not reproduce, as `{"attributes": ..., "metadata": ...}`
(with `"unversioned"` for an OME-Zarr group). The node documents the profile reads, and every other
object that no chunk accounts for, are referenced whole under `refkv_source/objects/`. The format's
document says it in full ([ome-zarr §8](../spec.md#8-source-metadata)).

## Try it

[example.py](example.py) zarrifies a public store and plots it with matplotlib. Its
dependencies are in its header (PEP 723), so it runs on its own, with refkv from PyPI:

```bash
uv run formats/ome-zarr/docs/example.py
```

An IDR image with a label image (idr0062, 1475 objects; CC BY 4.0), from
[corpus.txt](../conformance/corpus.txt).
Note the trailing `/`:

```bash
uv run refkv zarrify https://livingobjects.ebi.ac.uk/idr/zarr/v0.4/idr0062A/6001240.zarr/ 6001240.vzip
```

```
{"format": "ome-zarr", "groups": 3, "arrays": 7, "chunks": 1462, "emptyChunks": 0, "objects": 1475, "images": 2, "labels": 1, "droppedLabelLevels": 1, "plates": 0, "wells": 0, "fields": 0, "omeXml": 0, "otherObjects": 0, "listingRequests": 2}
```

This took 4 s and wrote a 201 KB archive, at spec/zarrify.md revision 16
([overview](../../../docs/zarrify/README.md#formats)). (`otherObjects`, the objects kept under
`refkv_source/objects/`, is new since then; it is 0 here, as every object is
a document or a chunk.) The label image had 4 levels to
its image's 3; one was dropped from its multiscale.

```python
import zarr
import refkv.zarr

g = zarr.open_group(refkv.zarr.open("6001240.vzip"), mode="r")
ome = g.attrs["ome"]
print(ome["version"], [a["name"] for a in ome["multiscales"][0]["axes"]], g["labels"].attrs["ome"]["labels"])
a = g["0"]
print(a.shape, a.dtype, a.chunks, a.metadata.dimension_names, a.metadata.chunk_key_encoding)
lab = g["labels/0"]
print(len(lab.attrs["ome"]["multiscales"][0]["datasets"]), sorted(lab.array_keys()), lab["0"].dtype)
print(a[0, 1, 100, 100:106])
```

```
0.5 ['c', 'z', 'y', 'x'] ['0']
(2, 236, 275, 271) uint16 (1, 1, 275, 271) ('c', 'z', 'y', 'x') V2ChunkKeyEncoding(separator='/')
3 ['0', '1', '2', '3'] int8
[ 9  9  9  9  8 10]
```

zarr-python's Zarr v2 reader gives the same values from the 0.4 store.

**In the browser.** Not on the live demo yet: it zarrifies only TIFF,
NDPI and ND2. A local build of the demo (see the [overview](../../../docs/zarrify/README.md))
migrates this store in about 2 s and shows the image in Neuroglancer, as
one layer with a control per channel. The demo page shows images only: for a plate it does not
draw the wells. A store that lists more than 100000 objects fails in the
browser with HTTP 507 (the IDR's `idr0001A/2551.zarr` plate, 102114
objects, is one).

## Viewing

The Neuroglancer fork (<https://github.com/d-v-b/neuroglancer>, branch `vzip`)
reads OME-Zarr 0.5 multiscales, the `v2` chunk key encoding and the `blosc`,
`gzip` and `zstd` codecs (and `zlib`, which archives named before d-v-b/refkv#90, but not yet
`numcodecs.zlib`); the image above renders through a local
build of the demo. It has no `bool`, `float16`, `int64` or `float64` data
type: images or label images of those types cannot be shown there.

## Supported and not supported

Supported:

- A Zarr v2 store whose root is an OME-NGFF 0.4 image, plate, well, or
  bioformats2raw collection (whose first image is 0.4); everything the
  [Zarr v2 page](../../zarr2/docs/README.md) lists for arrays and codecs.
- Images of 2 to 5 axes with scale and translation transformations; labels;
  HCS plates and wells with acquisitions; bioformats2raw layouts with or
  without `series`.

Rejected, because the output would not be valid OME-Zarr 0.5:

- A `version` other than `"0.4"` on a multiscale, plate, well or label, or a
  group that already has an `ome` attribute.
- Multiscales with invalid axes, missing or misordered transformations,
  transformations given by `path`, or levels not ordered from highest to
  lowest resolution.
- Label images with non-integer data, or with fewer levels than their image.
- Plates and wells whose paths, indices or acquisitions do not match.
- Everything the [Zarr v2 profile](../../zarr2/docs/README.md#supported-and-not-supported)
  rejects.

An array the Zarr v2 profile leaves out does not reject the store. It is left out here too, and an
image with a level left out, or with a level of `|S<n>` or `|V<n>` bytes, is not migrated: it stays
a plain group whose attributes are kept, unchanged, and so does what lists it (a labels group, a
well, a plate, a collection). The reasons are under `refkv_zarrified.ome-zarr.not_presented` and
`not_ome` on the root.

Not checked: what 0.4 only recommends (units, names, axis types beyond the
order rule), and the OME-XML. A 0.4 group below a root that is not 0.4 is
not migrated: the Zarr v2 profile keeps its attributes, unchanged, under
`refkv_zarrified.zarr2.attributes`.

## Performance

- **Listing:** S3 returns 1000 keys per request, sequentially. The IDR's
  S3 is path-style (bucket `idr`).
- **The archive grows with the number of chunks:** one `url` source and one
  entry per chunk, about 140 bytes each here.
- **Plates have many documents.** Every row, well and field is a group with
  its own documents. At revision 16 they were read one at a time, and for
  the IDR's `idr0072B/9512.zarr` (72 wells, 1440 fields) the Python command
  had not finished after 30 minutes, nor the local browser build after 2.
  The documents are now read concurrently, 16 requests at a time by default
  (`--workers N` in Python, `concurrency` in the browser), holding at most
  64 MiB ahead; this plate has not been timed since.
- Reading a chunk is one GET of the same object a 0.4 reader would fetch.

## How it's verified

[formats/ome-zarr/tests/test_ome_zarr_models.py](../tests/test_ome_zarr_models.py) zarrifies
every accepted synthetic OME-Zarr 0.4 store in [formats/ome-zarr/fixtures/](../fixtures/),
validates every input as OME-Zarr 0.4 and every output group as OME-Zarr 0.5 with the
`ome-zarr-models` package, compares every array with zarr-python's Zarr v2 reader, and reads
every object of the store back through the archive byte for byte; each store to reject is
rejected ([python/tests/ir/test_rejects.py](../../../python/tests/ir/test_rejects.py), from
[rejects.json](../conformance/rejects.json)). `compare.py` checks that the Python and browser outputs are
equivalent on those stores and on the 15 IDR stores of
[corpus.txt](../conformance/corpus.txt)
(images, labels, plates and a bioformats2raw plate; the 102114-object plate
with the Python command only).

- Profile: [formats/ome-zarr/spec.md](../../../formats/ome-zarr/spec.md#part-2-the-profile), which
  builds on [formats/zarr2/spec.md](../../../formats/zarr2/spec.md#part-2-the-profile)
- Rust core: the Zarr v2 store format ([rust/refkv-core/src/formats/zarr2/mod.rs](../../../rust/refkv-core/src/formats/zarr2/mod.rs),
  [rust/refkv-core/src/formats/zarr2/project.rs](../../../rust/refkv-core/src/formats/zarr2/project.rs)), OME-Zarr's test of a store
  ([rust/refkv-core/src/formats/ome_zarr/mod.rs](../../../rust/refkv-core/src/formats/ome_zarr/mod.rs)) and its OME layer,
  [rust/refkv-core/src/formats/ome_zarr/project.rs](../../../rust/refkv-core/src/formats/ome_zarr/project.rs), whose checks are the roles of
  [rust/refkv-core/src/formats/ome_zarr/schema.json](../../../rust/refkv-core/src/formats/ome_zarr/schema.json)
- Python host: [python/src/refkv/host/runs.py](../../../python/src/refkv/host/runs.py); browser host:
  [js/src/zarrify/ir/store.ts](../../../js/src/zarrify/ir/store.ts)
- Frozen reference: [conformance/zarrify/reference/refkv_reference/ome_zarr/](../../../conformance/zarrify/reference/refkv_reference/ome_zarr/)
  and [conformance/zarrify/reference/ts/ome-zarr/](../../../conformance/zarrify/reference/ts/ome-zarr/)
- Fixtures: [formats/ome-zarr/fixtures/](../fixtures/)
