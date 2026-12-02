# LIF

refkv turns an image file into an OME-Zarr dataset by writing a small archive
of references to the file's bytes, without copying the pixels
([overview](../../../docs/zarrify/README.md)). This page is about Leica LIF files, and the object
files (LOF) and extension files (LIFEXT) that LAS X writes.

## Who this is for

LIF (`.lif`) is what Leica's LAS X and LAS AF software saves a confocal or
widefield session as: one file holding every image of the session, in a tree
of folders, with an XML description of each image and of the instrument's
settings. A file often holds tens of images: z-stacks, time series, FRAP and
FRET series, tile scans and the merged images LAS X stitches from them.
Someone who wants to open one image of such a file in an OME-Zarr viewer, or
read a plane of it lazily over HTTP, has to convert the whole file today, or
read it with a LIF reader (liffile, readlif, Bio-Formats).

A LIF file is an XML header and one uncompressed block of pixels per image, so
refkv reads the header and the blocks' headers and writes an archive in which
every Zarr chunk is a plane of an image, or a band of its rows, where the file
holds it.

## What you get

A bioformats2raw collection of OME-Zarr 0.5 images, one per image of the file
in the order the XML lists them (`0`, `1`, ...), each with one array, `0`.

- **Axes:** `t`, `c`, `z`, `y`, `x`, each when the image has it (`y` and `x`
  always), whatever order the file stores them in: LAS X usually stores
  channels between Y and Z.
- **Tile scans:** each tile is an image of its own, named `<image> (tile <n>)`,
  with its stage position (`FieldX`, `FieldY`, `PosX`, `PosY`, `PosZ`) under
  `refkv_zarrified.lif.tile`. Tiles overlap and are not stitched; LAS X's
  merged image, when the file has one, is another image. Other dimensions that
  OME-NGFF has no axis for (a lambda scan's wavelengths, rotations) select
  images the same way, named `<image> (field <n>)`.
- **Data types:** `uint8`, `uint16`, `uint32` and `uint64` (12-bit data in
  `uint16`, with a display window of 0 to 4095), `float16`, `float32` and
  `float64`.
- **Chunks:** one plane of one channel, or of all channels when they are
  interleaved (RGB, with the `transpose` codec), or bands of its rows when a
  plane is over 16 MiB. No compression: the file has none.
- **Scale:** each dimension's `Length` over its elements less one, in micrometers (from
  meters) and seconds. No translation.
- **omero:** a channel per channel, colored by its LUT (`Red`, `Green`, ...).
- **Metadata:** each image's group holds its element of the XML (its name,
  path in the file's tree, `UniqueID`), its memory block, and every attribute of
  its dimensions and channels, as text, under `refkv_zarrified.lif`. The archive
  references the whole file at `refkv_source/file`, so anything else (the XML
  header, every block and any bytes after them) is read from the file itself.

A LOF is one image with this layout, and a LIFEXT file (pyramid levels and
histograms of a LIF file's images) its images with this layout, each with the
`MemoryBlockID` of the image of the LIF file it is of, as its `parent`. A LIF file
and its LIFEXT file do not name each other, so each is an input of its own.

A LAS X project, saved as an XLEF, XLCF, XLIF or XLLF document that names others and
the LOFs that hold its images, has the same layout: name the document at the top of the
set, and every image in a LOF is an image of the output, with its path in the tree of
elements, and the documents referenced under `refkv_source/objects/`. LAS X writes names in lower case, as in
`.%5Cmetadata%5Cseries010.xlif` for `Metadata/Series010.xlif`, so read a project from a
local directory, which refkv lists to find the file's real name. A plain web server cannot
list a directory, so over HTTP such a set is rejected, with a message that says to download
it. `--url` still names where the local copy will be served, as the archive's source:

```bash
uv run refkv zarrify Schnecke.xlef schnecke.vzip --url https://example.org/snail/Schnecke.xlef
```

**What is not read.** The images of a project in `Frame`s of TIFF, JPEG, PNG or BMP files are
not presented; the root's `refkv_zarrified.lif.not_presented` lists each, with its reason. FLIM
raw data (photon histograms) has no image; its block stays in the file.
[formats/lif/spec.md §7.5](../../../formats/lif/spec.md#75-what-the-profile-does-not-read)
says so.

## Source metadata

The root keeps the file's version; each image keeps its element of the XML (its name, its path in
the file's tree), its memory block, and every attribute of its dimensions and channels, as text, and
a tile of a tile scan its stage position. The format's document says it in full
([lif §5](../spec.md#5-source-metadata)).

## Try it

[example.py](example.py) zarrifies a public file and plots it with matplotlib: a tile scan's
four tiles, each drawn at its stage position, beside the image LAS X merged from them. Its
dependencies are in its header (PEP 723), so it runs on its own, with refkv from PyPI:

```bash
uv run formats/lif/docs/example.py
```

Or, from the command line, a smaller tile scan: four tiles, two channels, three planes and two
time points (227 KB, CC BY 4.0, Michael Goelzer), from
[corpus.txt](../conformance/corpus.txt):

```bash
uv run refkv zarrify https://downloads.openmicroscopy.org/images/Leica-LIF/michael/PR2729_frameOrderCombinedScanTypes.lif pr2729.vzip
```

```
{"format": "lif", "version": 2, "images": 1, "series": 4, "blocks": 2, "chunks": 48, ...}
```

The archive is 23 KB. Read tile 1:

```python
import zarr
import refkv.zarr

g = zarr.open_group(refkv.zarr.open("pr2729.vzip"), mode="r")
print(g["OME"].attrs["ome"]["series"])
tile = g["1"]
print(tile.attrs["ome"]["multiscales"][0]["name"])
print(tile.attrs["refkv_zarrified"]["lif"]["tile"])
a = tile["0"]
print(a.shape, a.dtype, a.chunks)
print(a[1, 0, 2, 40, 30:36])
```

```
['0', '1', '2', '3']
TileScan_001 (tile 1)
{'FieldX': '0', 'FieldY': '1', 'PosX': '0.00005359375', 'PosY': '0.00028640625', 'PosZ': '-2.03516769781777E-08'}
(2, 2, 3, 64, 64) uint8 (1, 1, 1, 64, 64)
[56 55 54 53 52 51]
```

These are liffile's values (`LifFile(path).images[0].asarray()[1, 1, 2, 0, 40,
30:36]`, whose axes are T, M, Z, C, Y, X as the file stores them).

## Supported and not supported

Supported:

- LIF files with their XML header and memory blocks, every image of the file's tree, tile
  scans (each tile an image) and other field dimensions.
- LOF files, with LAS X's XML or the bare `Data` element of older writers, and LIFEXT files.
- LAS X projects: XLEF, XLCF, XLIF and XLLF documents and the LOFs they name, from a local
  directory, or over HTTP when their names are written as their files have them.
- Every bit depth the XML describes in whole bytes, as `uint8` to `uint64`, and `float16` to
  `float64`; planar and interleaved (RGB) channels.

Rejected:

- A project's name that leaves the named file's directory: name the document at the top of the set.
- A project's document or LOF that is absent, including, over HTTP, one whose name is written in
  another case than the file has.
- Bit-packed data, other data types, an image whose channels differ in type, and channels that
  are neither planar nor interleaved
  ([spec §7.6](../../../formats/lif/spec.md#76-decisions)).

Kept but not presented: FLIM raw data, whose blocks stay in the file.

## Checked against

liffile, the reference Python reader
(`formats/lif/tests/test_lif.py`): every image of every synthetic file
(`formats/lif/fixtures`, written byte for byte by
`formats/lif/generators/write_fixtures.py`) reads as liffile reads it. The five public files of the corpus, from 227 KB to
3 GB, read as liffile reads them.
