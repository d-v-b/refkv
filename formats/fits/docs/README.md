# FITS

refkv turns an image file into a Zarr hierarchy by writing a small archive of
references to the file's bytes, without copying the pixels
([overview](../../../docs/zarrify/README.md)). This page is about FITS files.

## Who this is for

FITS (`.fits`, `.fz`, `.fits.gz`, `.fits.bz2`) is the archive format of astronomy: HST and JWST
exposures and mosaics, Rubin and Euclid images, DECam, Pan-STARRS, Legacy
Surveys and ZTF survey products, spectra and light curves, and radio cubes.
A file is a sequence of HDUs (header-data units), each a header of 80-byte
cards and a block of data: an image, a table, or a tile-compressed image
(what `fpack` writes to `.fz` files, the ground-based archives' usual form).
Someone who wants to read one chip of a multi-extension file lazily over
HTTP, open a `.fz` file in a Zarr reader without `funpack`, or put a mosaic
next to other arrays in a Zarr store has to convert it today.

refkv reads the headers (and, for a tile-compressed image, its table of
tile descriptors), never the data, and writes an archive in which every HDU
is a node: an image is an array whose chunks are byte ranges of the file,
a tile-compressed image an array whose chunks are runs of its compressed
tiles, decoded by the `refkv.fits_tiles` codec, and a binary table an array of
`struct` rows, with its heap as bytes. Every header's cards come along.

## What you get

A Zarr v3 group at the archive root, with one child per HDU at the path of
its index (`0`, `1`, …), and no OME-NGFF metadata: FITS axes are sky
coordinates, spectral axes and table rows, which the world coordinate
system cards describe for astropy and the viewers.

- **Images** (the primary with data, `IMAGE` extensions): an array of the
  FITS axes reversed (`[NAXIS2, NAXIS1]` for a 2-D image), of the `BITPIX`
  type (`uint8`, `int16`, `int32`, `int64`, `float32`, `float64`),
  big-endian `bytes` codec, chunks of at most 1 MiB cut along the slowest
  axis that allows it. The stored values: `BSCALE`, `BZERO` and `BLANK` are
  recorded in the node's metadata, not applied (a `uint16` image stored as
  `int16` with `BZERO = 32768` is an `int16` array).
- **Tile-compressed images** (`BINTABLE` with `ZIMAGE = T`): an array of
  the image's shape and type, chunked by runs of tiles up to 1 MiB
  decoded (128 rows of a DECam chip, 18 tiles of a Legacy Surveys brick),
  with the `refkv.fits_tiles` codec: `RICE_1`, `GZIP_1`, `GZIP_2` and
  `NOCOMPRESS` tiles, quantized floats dequantized with cfitsio's dither.
  Each chunk is one byte range of the heap (tiles are stored one after the
  other) behind a small prefix that carries every tile's length, scale and
  zero, so the codec needs nothing but the chunk's bytes.
- **Tables** (`BINTABLE`, `TABLE`): a group with the arrays `rows` and `heap`
  (the variable-length arrays, as bytes), and the column definitions in the
  group's metadata. A binary table's `rows` is one `struct` per row, a field
  per column, so `g["1/rows"][:10]["FLUX"]` reads a column of ten rows; a
  `5E` column is a nested `struct` of the fields `0` to `4`. A variable-length
  column's field holds its `(n, o)` descriptor into the heap: its values are of
  a different length in every row, which no fixed-size element holds. An ASCII
  table's rows, and a binary table's whose columns cannot be written as a
  `struct`, are `[NAXIS2, NAXIS1]` of `uint8`, with the reason in the node's
  `not_struct`.
- **Compressed files** (`.fits.gz`, `.fits.bz2`, SDSS's frames among them):
  the same nodes and metadata, each array one chunk, the whole file. Its
  codecs decode the file and keep the array's bytes (`gzip` or `numcodecs.bz2`,
  then `refkv.skip`, then `bytes`). Reading any value fetches and decodes the
  whole file, and a second array of the file does that again: for one chip of
  a large mosaic, decompress the file first.
- **Empty HDUs** (`NAXIS = 0`, the empty primary of a multi-extension file):
  a group with the header's cards.
- **Cards:** every HDU's node carries its header as `[keyword, value,
  comment]` triples under `refkv_zarrified.fits.cards`, typed (logicals,
  integers, reals, strings with `CONTINUE` joined, `HIERARCH` keywords), in
  order with duplicates, up to 64 KB of JSON; the root carries the table of
  HDUs (type, name, version, offsets, compression) and the primary's cards.
  The archive references the whole file at `refkv_source/file`, so
  anything else is read from the file itself.

**What is not expressed.** The world coordinate system is kept as cards,
not interpreted (astropy.wcs reads them from the node's metadata); value
scaling, in images and in table columns, is recorded, not applied; a column is
a field of its table's rows, not an array of its own.
[formats/fits/spec.md §8](../../../formats/fits/spec.md#8-what-the-layout-does-not-express)
lists them.

## Source metadata

The root keeps a row per HDU (its type, name, `BITPIX`, axes, offsets and any tile compression) and
the primary header's cards. Each HDU's node keeps its own header's cards, as keyword, value and
comment ([fits §5](../spec.md#5-source-metadata), where a budget applies), an image's scaling and
unit, and a table's columns.

## Try it

[example.py](example.py) zarrifies a public file and plots it with matplotlib. Its
dependencies are in its header (PEP 723), so it runs on its own, with refkv from PyPI:

```bash
uv run formats/fits/docs/example.py
```

A Legacy Surveys brick (DR10, `g` band): 3600 × 3600 float32, RICE
compressed in 100 × 100 tiles with subtractive dithering, 11 MB, from
[corpus.txt](../conformance/corpus.txt):

```bash
uv run refkv zarrify https://portal.nersc.gov/cfs/cosmo/data/legacysurvey/dr10/south/coadd/000/0001m002/legacysurvey-0001m002-image-g.fits.fz brick.vzip
```

```
{"format": "fits", "hdus": 2, "kinds": {"empty": 1, "image": 1}, "arrays": [{"path": "1", "shape": [3600, 3600], "dataType": "float32", "chunkShape": [100, 1800], "compression": "RICE_1"}], "chunks": 72, "cards": 171, "tables": 0, ...}
```

The archive is 109 KB; zarrifying read 96 KB of the file (the two
headers and the 1296-row table of tile descriptors). Read the image:

```python
import zarr
import refkv.zarr

g = zarr.open_group(refkv.zarr.open("brick.vzip"), mode="r")
print(g.attrs["refkv_zarrified"]["fits"]["hdus"][1]["compression"])
a = g["1"]
print(a.shape, a.dtype, a.chunks)
print(a[1800:1803, 1800:1804])
print([c for c in a.attrs["refkv_zarrified"]["fits"]["cards"] if c[0] in ("CTYPE1", "CRVAL1", "BUNIT")])
```

```
{'type': 'RICE_1', 'parameters': {'BLOCKSIZE': 32, 'BYTEPIX': 4}, 'zbitpix': -32, 'tile': [100, 100], 'quantize': 'SUBTRACTIVE_DITHER_2', 'dither_seed': 6049, 'zblank': None, 'tiles': 1296}
(3600, 3600) float32 (100, 1800)
[[ 0.00104921  0.00260768 -0.00169845 -0.00120833]
 [ 0.00286447 -0.00218325 -0.00076782 -0.00165043]
 [ 0.00144809  0.00024898  0.00051489 -0.00029411]]
[['CTYPE1', 'RA---TAN', 'TANgent plane'], ['CRVAL1', 0.125, 'Reference RA'], ['BUNIT', 'nanomaggy', 'AB mag = 22.5 - 2.5*log10(nanomaggy)']]
```

These are astropy's values (`fits.open(path)[1].data[1800:1803, 1800:1804]`)
to within the last bits of the dequantization: the convention computes
`(I − R + 0.5) × ZSCALE + ZZERO` in binary64 with each operation rounded,
where a build of cfitsio may fuse the multiply and the add. Reading those
three rows fetched one chunk: 18 tiles, one range of the heap.

**In the browser.** The demo page zarrifies a FITS file and serves it as
Zarr; the Neuroglancer fork displays uncompressed images, and
tile-compressed ones once it has the `refkv.fits_tiles` codec (the Rust core
exports it to wasm as `vz_fits_tiles_decode`).

## Supported and not supported

Supported:

- Images of every `BITPIX`, multi-extension files, `NAXIS = 0` HDUs,
  special records after the last HDU, a truncated final block.
- Whole files in gzip or bzip2, of any number of members or streams, but for a
  tile-compressed image in one.
- Tile-compressed images with `RICE_1` (`BLOCKSIZE` 16 or 32, `BYTEPIX` 1,
  2 or 4), `GZIP_1`, `GZIP_2` and `NOCOMPRESS`, tiles of any shape,
  quantized floats with `NO_DITHER`, `SUBTRACTIVE_DITHER_1` and
  `SUBTRACTIVE_DITHER_2`, `ZBLANK` as a card or a column, tiles stored as
  gzip fallbacks, absent tiles, unused heap bytes between tiles, `P` and
  `Q` descriptors.
- Binary tables as `struct` rows, ASCII tables as bytes.

Rejected:

- A tile-compressed image inside a whole-file gzip or bzip2: its tiles have
  no byte ranges to reference; decompress the file first, which leaves a `.fz`.
- Whole-file compressed files past the budget `fits.max_stream`: zarrifying holds the file in
  memory to decode it twice, and a reader would hold it, and all it decodes to, to read any of it.
- Non-conforming files (`SIMPLE = F`), files whose first card is
  `XTENSION`, random groups (`GROUPS = T`), tile-compressed tables
  (`ZTABLE = T`), `HCOMPRESS_1` and `PLIO_1` compression, the deprecated
  `UNCOMPRESSED_DATA` column and `NULL_PIXEL_MASK`.
- Cards with bytes outside printable ASCII, mandatory cards out of order or not integers, a header
  without an `END` card where the rest of the file holds no more whole cards than the budget
  `fits.max_header` does (a plain rejection, not that budget's error,
  [fits §9.3](../spec.md#93-checks)), data past the end of the file, tiles stored out of order in
  the heap.
- An input past a budget of the profile's, refused with `BudgetExceeded` naming its limit
  (`fits.<name>`), which a caller raises to read the input in full: the budgets and their defaults
  are the source model's `budgets` and `limits`
  ([rust/refkv-core/src/formats/fits/schema.json](../../../rust/refkv-core/src/formats/fits/schema.json)),
  and [fits §9.3](../spec.md#93-checks) says what each bounds
  ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)).

## Performance

- Zarrifying reads each header in one 64 KiB window (several small HDUs
  share one), and a tile-compressed image's table of descriptors (8 to 24
  bytes per tile) in one range. A DECam exposure of 61 chips reads about
  10 MB of a 331 MB file; a plain multi-extension file reads its headers
  alone.
- A compressed file is the exception: zarrifying reads it all and decodes it
  twice, and a reader reads it all for any value. An SDSS frame of 4 MiB is
  quick; a 2 GiB file is not.
- Reading a chunk of an image is one range request of at most 1 MiB; of a
  tile-compressed image, one range of its tiles' streams (about 170 KB for
  128 DECam rows), decoded in Rust.
- The archive has one entry per chunk: 72 for a Legacy Surveys brick, about
  2000 for a DECam exposure.

## How it's verified

`formats/fits/tests/test_fits.py` zarrifies the synthetic FITS files, reads
them back through `python/src/refkv` and zarr-python, and compares every
HDU's values and cards with astropy's; the inputs to reject are listed with
their messages in [rejects.json](../conformance/rejects.json). The Rust core's tests check the RICE decoder and the
dequantizer against streams and values astropy's codec produced.
`compare.py` checks that the Python and browser outputs are equivalent on
those files and on the public files of
[corpus.txt](../conformance/corpus.txt).

- Convention and profile: [formats/fits/spec.md](../../../formats/fits/spec.md)
- Rust core: [rust/refkv-core/src/formats/fits/mod.rs](../../../rust/refkv-core/src/formats/fits/mod.rs), the codec [rust/refkv-core/src/formats/fits/codec.rs](../../../rust/refkv-core/src/formats/fits/codec.rs)
- Fixtures: [formats/fits/fixtures/](../fixtures/)
- Design: [formats/fits/plan.md](../plan.md)
