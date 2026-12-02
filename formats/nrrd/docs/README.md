# NRRD

refkv turns an image file into an OME-Zarr dataset by writing a small archive of references to
the file's bytes, without copying the pixels ([overview](../../../docs/zarrify/README.md)). This page is about NRRD
volumes.

## Who this is for

NRRD (`.nrrd`, or a detached header `.nhdr` beside its data file) is Teem's format, and the
working format of 3D Slicer, ITK-SNAP and diffusion MRI tools; the IMPC's embryo scans are
shared as NRRD. A NRRD file is a short text header followed by one block of data, raw or
compressed with gzip, so refkv reads the header and writes an archive whose chunks are ranges of
that block.

## What you get

One OME-Zarr 0.5 image at the archive root, with one array, `0`.

- **Axes:** placed by the header's `kinds` (and, without them, its `space directions`): two or
  three spatial axes are `x`, `y` and `z` in the header's order (its first, fastest axis is `x`),
  a `time` axis is `t`, and one other axis (a color, a vector, a diffusion list) is `c`.
- **Data types:** every NRRD scalar type (`int8` to `uint64`, `float`, `double`), by any of its
  names.
- **Chunks:** raw data as the file stores it, cut into equal runs of at most 128 KiB, as for
  NIfTI. Gzip data is **one chunk** of the whole array: a gzip stream has no index to cut it by,
  so the chunk references the whole stream and the `gzip` codec decompresses it. Nothing is
  copied, but reading any value decompresses the whole volume, and a stream of more than 2 GiB is
  past a reader's default bytes per `get` ([refkv §6.7](../../../spec/refkv.md#67-reader-policy) rule 5): raise `max_get_bytes` to read it.
- **Codecs:** `transpose` when the axes are stored in another order (a color axis fastest),
  `bytes` in the header's byte order, and `gzip` for gzip data.
- **Scale and translation:** from `space directions` and `space origin` when the directions are
  axis-aligned with a positive step; otherwise the directions' lengths (a flipped or oblique
  volume is not rotated, and has no translation), or `spacings`. Units from `space units` or
  `units` (`mm`, `um`, `s`, ...).
- **Header:** every field, as written, every key/value pair (such as a diffusion scan's
  gradients) and every comment, under `refkv_zarrified.nrrd`. The header file (and a detached
  header's data file, where no chunk references it whole) is referenced under
  `refkv_source/objects/`.
- **omero:** R, G, B (A) channels for an `RGB-color` (`RGBA-color`) axis of `uint8`, or a
  display window from the `min` and `max` fields.

## Source metadata

Read [as a store](../../../spec/zarrify.md#18-files-read-as-stores): the header file, and a detached
header's data file. The root keeps every field as written, every key/value pair and comment, and
what the layout derives from them (the data type, the encoding, each axis's image axis, whether the
orientation is applied). The format's document says it in full
([nrrd §5](../spec.md#5-source-metadata)).

## Try it

[example.py](example.py) zarrifies two public files (a gzip `.nrrd`, and a detached `.nhdr` with
its raw data file) and plots them with matplotlib. Its dependencies are in its header (PEP 723),
so it runs on its own, with refkv from PyPI:

```bash
uv run formats/nrrd/docs/example.py
```

pynrrd's test volume (MIT), from [corpus.txt](../conformance/corpus.txt):

```bash
uv run refkv zarrify https://raw.githubusercontent.com/mhe/pynrrd/96bf87b78bde03987c09346ceffe0bb85a8f4214/nrrd/tests/data/BallBinary30x30x30_gz.nrrd ball.vzip
```

```
{"format": "nrrd", "sizes": {"z": 30, "y": 30, "x": 30}, "dataType": "int16", "encoding": "gzip", "detached": false, "dataFile": "BallBinary30x30x30_gz.nrrd", "chunkShape": [30, 30, 30], "chunks": 1, "orientation": true, "translation": true, ...}
```

The archive is 5 KB. Read it:

```python
import zarr
import refkv.zarr

g = zarr.open_group(refkv.zarr.open("ball.vzip"), mode="r")
print(g.attrs["refkv_zarrified"]["nrrd"]["fields"]["space directions"])
a = g["0"]
print(a.shape, a.dtype, a.chunks)
```

```
(1,0,0) (0,1,0) (0,0,1)
(30, 30, 30) int16 (30, 30, 30)
```

A detached header is named by its `.nhdr` file; its data file is found beside it, by the name its
`data file` field gives, over HTTP or on disk.

## Supported and not supported

Supported:

- Attached headers (`.nrrd`) and detached headers with one data file (`.nhdr`), magics
  `NRRD0001` to `NRRD0005`.
- The raw and gzip encodings, either byte order, `line skip`, and `byte skip` (including −1 for
  raw data at the end of its file; with gzip data, of the decompressed bytes, by a `refkv.skip`
  codec).

Rejected, each with a message that says why:

- The ascii (`text`, `txt`) and hex encodings: their values are text, which no chunk can
  reference as binary.
- The bzip2 encoding: no Zarr codec that both of refkv's readers decode.
- `byte skip: -1` with gzip data (it counts back from an end only decompressing can find).
- Detached headers with several data files (`LIST`, or a `%d` pattern), a data file outside the
  header's directory, or one that is missing.
- The `block` type, and axes OME-NGFF cannot place: one spatial axis or more than three, or two
  time or channel axes.

## How it's verified

`formats/nrrd/tests/test_nrrd.py` zarrifies the synthetic inputs of [formats/nrrd/fixtures/](../fixtures/)
with the Python host, reads them back through zarr-python, and compares the values with pynrrd's
reading; `formats/nrrd/tests/test_nrrd_root.py` compares the axes, the scales, the translation and
every header field with pynrrd's, and
`rust/refkv-core/tests/nrrd.rs` checks the layout and each rejection.

- Profile: [formats/nrrd/spec.md](../../../formats/nrrd/spec.md#part-2-the-profile)
- Core: [rust/refkv-core/src/formats/nrrd/mod.rs](../../../rust/refkv-core/src/formats/nrrd/mod.rs)
