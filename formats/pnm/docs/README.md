# PNM

refkv turns an image file into an OME-Zarr dataset by writing a small archive
of references to the file's bytes, without copying the pixels
([overview](../../../docs/zarrify/README.md)). This page is about PNM files:
Netpbm's gray (PGM) and color (PPM) images.

## Who this is for

PGM and PPM (`.pgm`, `.ppm`, `.pnm`) are the simplest image files there are: a
few numbers as text, then the samples. Camera tools (dcraw), computer vision
datasets and benchmarks, simulations and image processing courses write them,
because any program can. Someone who wants to read a tile of a large one over
HTTP, or put it next to other arrays in a Zarr store, has to convert it today.

The samples are stored whole and uncompressed, so refkv reads the header and
writes an archive in which every Zarr chunk is a run of at most 1 MiB of them.

## What you get

One OME-Zarr 0.5 image at the archive root, with one array, `0`.

- **Axes:** `y`, `x` for a gray image, and `c`, `y`, `x` for a color one, `c` its
  red, green and blue. The file holds a pixel's three samples together, so a
  color image's chunks hold all three, and zarr's `transpose` codec puts `c` first.
- **Data types:** `uint8` for the maxval 255, and `uint16` for 65535, read
  big-endian, as the file has it.
- **Chunks:** the rows as the file stores them, cut into equal blocks of at
  most 1 MiB.
- **omero:** a channel of each sample, with a display window from 0 to the maxval.
- **Header:** the magic, the width, the height, the maxval and every comment,
  under `refkv_zarrified.pnm`. The archive references the whole file at
  `refkv_source/file`, so any bytes after the samples are read from there.

**What is not expressed.** A PNM file has no pixel size, so the scale of each
axis is 1, without a unit. Its samples are not linear in light, and nothing in
it says which transfer function they have: the array holds them as stored.
[formats/pnm/spec.md §7](../../../formats/pnm/spec.md#7-what-the-layout-does-not-express)
lists what is left out.

## Try it

[example.py](example.py) zarrifies a public file and plots it with matplotlib. Its
dependencies are in its header (PEP 723), so it runs on its own, with refkv from PyPI:

```bash
uv run formats/pnm/docs/example.py
```

A color image from Pillow's tests, from [corpus.txt](../conformance/corpus.txt):

```bash
uv run refkv zarrify https://raw.githubusercontent.com/python-pillow/Pillow/2890840ffa893abcc66f678807e8e9d4014d4ba8/Tests/images/hopper.ppm hopper.vzip
```

```
{"format": "pnm", "magic": "P6", "sizes": {"c": 3, "y": 128, "x": 128}, "dataType": "uint8", "maxval": 255, "chunkShape": [3, 128, 128], "chunks": 1, "comments": 1, ...}
```

The archive is 2.6 KB. Read the image:

```python
import zarr
import refkv.zarr

g = zarr.open_group(refkv.zarr.open("hopper.vzip"), mode="r")
print([a["name"] for a in g.attrs["ome"]["multiscales"][0]["axes"]])
print(g.attrs["refkv_zarrified"]["pnm"])
a = g["0"]
print(a.shape, a.dtype, a.chunks)
print(a[:, 64, 64])
```

```
['c', 'y', 'x']
{'magic': 'P6', 'width': 128, 'height': 128, 'maxval': 255, 'comments': [{'latin1': 'File written by Adobe Photoshop¨ 4.0'}]}
(3, 128, 128) uint8 (3, 128, 128)
[173  70  55]
```

These are Pillow's values of the pixel (`Image.open(path).getpixel((64, 64))`).
The comment, which Adobe Photoshop wrote, is not UTF-8, so its text is tagged
as Latin-1.

## Viewing

Any OME-Zarr 0.5 viewer that can read the references displays the image. The
Neuroglancer fork (<https://github.com/d-v-b/neuroglancer>, branch `vzip`) has
both data types.

## Supported and not supported

Supported:

- Binary PGM (`P5`) and PPM (`P6`) files of one image, with the maxval 255 or
  65535, and comments anywhere whitespace lets one start.

Rejected, with the reason:

- Plain (text) PBM, PGM and PPM (`P1`, `P2`, `P3`), binary PBM (`P4`) and PAM (`P7`).
- A maxval other than 255 and 65535.
- A file of several images, and one whose samples do not all fit in it.
- A comment that starts straight after the magic or a number, as in `255#`:
  readers disagree on where the samples then start.

### In the browser

The browser code ([js/](../../../js/README.md)) runs the same Rust core, and
reads and rejects the same files.

## Performance

- Zarrifying reads the first 64 KiB of the file (more, up to 1 MiB, only while
  a longer header needs it), and the 3 bytes after the samples, to see that no
  other image follows.
- Reading a chunk is one range request of at most 1 MiB.
- The archive has one entry per chunk, beside its documents.

## How it's verified

`formats/pnm/tests/test_pnm.py` zarrifies the synthetic PNM files, reads them
back through `python/src/refkv` and zarr-python, and compares the values with
netpbmfile's and Pillow's (Pillow reduces 16-bit color to 8 bits, so those
files are netpbmfile's alone); the inputs to reject are listed with their
messages in [rejects.json](../conformance/rejects.json). `compare.py` checks
that the Python and browser outputs are equivalent on those files and on the
public files of [corpus.txt](../conformance/corpus.txt).

- Profile: [formats/pnm/spec.md](../../../formats/pnm/spec.md#part-2-the-profile)
- Rust core: [rust/refkv-core/src/formats/pnm/mod.rs](../../../rust/refkv-core/src/formats/pnm/mod.rs)
- Fixtures: [formats/pnm/fixtures/](../fixtures/)
