# Nikon ND2

refkv turns an image file into an OME-Zarr dataset by writing a small archive
of references to the file's bytes, without copying the pixels
([overview](../../../docs/zarrify/README.md)). This page is about Nikon ND2 files.

## Who this is for

Nikon's NIS-Elements writes every acquisition of a Nikon microscope as an
`.nd2` file: time-lapses, z-stacks, multi-position screens and spectral
images, from a few megabytes to tens of gigabytes. They pile up on
acquisition PCs and lab servers, and are deposited as-is in the BioImage
Archive and on Zenodo. The people who have them want to look at a deposited
dataset, or analyze it with zarr-python, without downloading 20 GB and
converting it with Bio-Formats.

refkv reads the file's chunk map, metadata and frame headers (a few batches
of range requests, even for a 4.6 GB time-lapse) and writes an archive in
which every Zarr chunk is one frame of the file, or a block of its rows.
Stage positions become separate images placed where the stage was.

ND2 files are zarrified by refkv's Rust core,
[rust/refkv-core](../../../rust/refkv-core/), the same code in Python and (built
for WebAssembly) in the browser: it parses the file into an intermediate
representation (IR), plans the range requests, and projects the IR onto the
ND2 convention. Installing refkv builds it, which needs a Rust toolchain
([overview](../../../docs/zarrify/README.md#two-ways-to-run-it)).

## What you get

A bioformats2raw layout of OME-Zarr 0.5 images: `OME/` lists the series, and
each stage position `p` is an image at `<p>/` with one array, `<p>/0`.

- **Axes:** `t` (when there is a time loop), `c` (when there is more than
  one component), `z` (when there is a z loop), `y`, `x`.
- **Data types:** `uint8`, `uint16` or `float32`.
- **Chunks:** one frame per chunk, all channels together (behind a
  `transpose` codec, since ND2 interleaves them). Frames with padded rows are
  split into row blocks, one range per row, so the padding is skipped.
- **Codecs:** `bytes`, or `bytes` then `numcodecs.zlib` for losslessly compressed
  files.
- **Scale:** the pixel size (with its aspect ratio), the z step and the time
  step, in micrometers and seconds.
- **Translation:** each position's stage coordinates, through the camera's
  stage matrix, when the image is calibrated.
- **omero:** channel names, colors and a display window from the
  significant bits.
- **Metadata:** the root's `refkv_zarrified.nd2` holds the file's signature
  and its decoded metadata chunks (image attributes, experiment, picture
  metadata, text info and the like) that fit the root's budget. The archive
  references the whole file at `refkv_source/file`
  ([conventions §8](../../../spec/conventions.md#8-the-sources-bytes)), so
  everything else (every chunk, the chunk map, the frames' timestamps) is read
  from the file itself.

## Source metadata

The root keeps the file's signature and its decoded metadata chunks (attributes, experiment, picture
metadata, text info) that fit its budget. The format's document says it in full
([nd2 §5](../spec.md#5-source-metadata)).

## Try it

[example.py](example.py) zarrifies a public file and plots it with matplotlib. Its
dependencies are in its header (PEP 723), so it runs on its own, with refkv from PyPI:

```bash
uv run formats/nd2/docs/example.py
```

The outputs below were recorded at spec/zarrify.md revision 16
([overview](../../../docs/zarrify/README.md#formats)). The summary line now also has the
members `planner` (the read planner's counts of batches, ranges and
requests) and `elements` (the size of the file's IR), shown as `…` here:
their values were not measured again.

A five-channel z-stack from BioImage Archive S-BIAD2077 (263 MB), from
[corpus.txt](../conformance/corpus.txt):

```bash
uv run refkv zarrify https://ftp.ebi.ac.uk/biostudies/fire/S-BIAD/077/S-BIAD2077/Files/373_230614_A1_Blk_Reg2_40x.nd2 373_A1.vzip
```

```
{"format": "nd2", "sizes": {"z": 25, "c": 5, "y": 1024, "x": 1024}, "dataType": "uint16", "compressed": false, "paddedRows": false, "rowBlock": 1024, "positions": 1, "frames": 25.0, "missing": 0.0, "channels": ["DAPI", "EGFP", "dTomato", "Alx647", "TD"], "planner": {…}, "elements": …}
```

This took 3 s and wrote an 8 KB archive at revision 16.

```python
import zarr
import refkv.zarr

root = zarr.open_group(refkv.zarr.open("373_A1.vzip"), mode="r")
print(root["OME"].attrs["ome"]["series"])
img = root["0"]
ms = img.attrs["ome"]["multiscales"][0]
print([a["name"] for a in ms["axes"]], ms["datasets"][0]["coordinateTransformations"])
print([c["label"] for c in img.attrs["ome"]["omero"]["channels"]])
a = img["0"]
print(a.shape, a.dtype, a.chunks)
print(a[:, 12, 512, 512])
```

```
['0']
['c', 'z', 'y', 'x'] [{'type': 'scale', 'scale': [1, 0.65, 0.10347661828209107, 0.10347661828209107]}, {'type': 'translation', 'translation': [0, 0, -344.2956664885127, -6211.658030298999]}]
['DAPI', 'EGFP', 'dTomato', 'Alx647', 'TD']
(5, 25, 1024, 1024) uint16 (5, 1, 1024, 1024)
[ 167  183 2091    0 1574]
```

**In the browser.** The live demo opens the same file and shows it in
Neuroglancer with one composited layer, a checkbox, color and contrast per
channel:
<https://d-v-b.github.io/refkv-demo/image-to-zarr/?url=https%3A%2F%2Fftp.ebi.ac.uk%2Fbiostudies%2Ffire%2FS-BIAD%2F077%2FS-BIAD2077%2FFiles%2F373_230614_A1_Blk_Reg2_40x.nd2>.
It was ready in about 1 s, from 9 range requests (at revision 16, before
the read planner). Every ND2 file of the
corpus is on ftp.ebi.ac.uk or Zenodo, which both allow cross-origin reads.

## Viewing

The Neuroglancer fork (<https://github.com/d-v-b/neuroglancer>, branch `vzip`)
displays ND2 archives: all three data types, the `bytes` codec and losslessly compressed
files' `numcodecs.zlib` are among those it reads. The z-stack above, which is
uncompressed, renders through the live demo. A multi-position
file is shown as one layer per position, placed at its stage coordinates.

## Supported and not supported

Supported:

- ND2 format version 3 and later.
- Time loops (including multi-phase ones), stage-position loops and z
  loops; spectral loops become channels.
- 8- and 16-bit integer and 32-bit float pixels, with as many components as the budget
  `nd2.components` allows.
- Uncompressed frames, padded or not, and losslessly (zlib) compressed
  frames. Frames missing from the file read as zeros.

Rejected:

- Legacy ND2 files (JPEG 2000 containers from NIS-Elements before version
  3): `not a file of any supported format`.
- Uncompressed files whose frame headers differ in name length, or whose
  frame data is shorter than the frame.
- An input past a budget of the profile's, refused with `BudgetExceeded` naming its limit
  (`nd2.<name>`), which a caller raises to read the input in full: the budgets and their defaults
  are the source model's `budgets` and `limits`
  ([rust/refkv-core/src/formats/nd2/schema.json](../../../rust/refkv-core/src/formats/nd2/schema.json)),
  and [nd2 §2.2](../spec.md#22-lite-variant), [§7.1](../spec.md#71-chunks) and
  [§7.2](../spec.md#72-rejection) say what each bounds
  ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)).
- Lossy compression and tiled frames.
- Other loop types, and two loops of the same kind.

### In the browser

The browser code ([js/](../../../js/README.md)) reads ND2 (format version 3 and later):

- Time (including multi-phase), stage-position and Z loops; positions become
  a bioformats2raw layout with one image per position, placed at its stage
  coordinates.
- Channels and RGB components, with names, colors and contrast windows in
  `omero`; pixel size, Z step and time step as scales.
- Uncompressed frames (padded rows become one range per row, dropping the
  padding) and losslessly compressed (zlib) frames.

Not supported, and refused with HTTP 422: legacy (JPEG 2000) ND2 files,
lossy compression, tiled frames, and other loop types.

## Performance

- Zarrifying reads the chunk map, the metadata chunks and the header of
  every frame. The read planner batches these reads, runs up to 8 requests
  at a time in Python (`--connections`) and packs ranges into multi-range
  requests where the server supports them. (At revision 16, which read only
  the first and last frames' headers of an uncompressed file, this 263 MB
  file took 9 requests, and a 4.6 GB, 525-frame time-lapse 12.)
- A chunk is one contiguous range of the file, so a frame read is one
  request. Padded frames are the exception: one range per row, which the
  refkv readers merge into one request when the padding between rows is
  within their policy's coalescing gap (`max_coalesce_gap`, 64 KiB by default).

## How it's verified

`formats/nd2/tests/test_nd2_read_back.py` zarrifies the synthetic ND2
files (compressed frames, padded rows, multi-phase time loops, disabled
positions, missing frames, float data) and compares every chunk, read
through zarr-python, with the pixels their generator wrote, and the root's
decoded chunks with the `nd2` package's decoding;
`python/tests/ir/test_rejects.py` checks that the inputs to reject are
rejected. `design/experiments/verify_nd2_vzip.py` compares archives of public files
with the `nd2` package. `compare.py` compares three zarrifiers
([overview](../../../docs/zarrify/README.md#the-implementations-agree)) on the synthetic files
and the 17 public files of
[corpus.txt](../conformance/corpus.txt): the Python
and browser hosts of the core must write the same archive, `refkv_source`
included, and both must match, outside `refkv_source`, the frozen reference:
the Python ND2 profile refkv shipped before the core.

- Profile: [formats/nd2/spec.md](../../../formats/nd2/spec.md#part-2-the-profile); convention:
  [formats/nd2/spec.md](../../../formats/nd2/spec.md)
- Rust core: [rust/refkv-core/src/formats/nd2/mod.rs](../../../rust/refkv-core/src/formats/nd2/mod.rs)
  (the parser) and [rust/refkv-core/src/formats/nd2/project.rs](../../../rust/refkv-core/src/formats/nd2/project.rs)
  (the projection)
- Python host: [python/src/refkv/host/](../../../python/src/refkv/host/); browser host:
  [js/src/zarrify/ir/](../../../js/src/zarrify/ir/)
- Frozen reference: [conformance/zarrify/reference/refkv_reference/nd2/](../../../conformance/zarrify/reference/refkv_reference/nd2/)
  and [conformance/zarrify/reference/ts/nd2/](../../../conformance/zarrify/reference/ts/nd2/)
- Fixtures: [formats/nd2/fixtures/](../fixtures/)
