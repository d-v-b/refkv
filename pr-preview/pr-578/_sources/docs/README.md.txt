# refkv documentation

refkv defines reference semantics for key-value storage: a value is either bytes or a reference to
byte ranges of other objects, and any key-value store that can tell the two
apart can hold references ([spec](../spec/refkv.md)). vzip is its single-file
binding: a vzip archive keeps such a store in one ordinary ZIP file
([spec/bindings/vzip.md](../spec/bindings/vzip.md)).

[COMPARISON.md](../design/COMPARISON.md) compares vzip with kerchunk JSON, kerchunk Parquet and Icechunk on the same virtual dataset, read over HTTP.

## Demos

Live demos are at https://d-v-b.github.io/refkv-demo/. For example, [image files to zarr](https://d-v-b.github.io/refkv-demo/image-to-zarr/) zarrifies a remote file or store in any of [the formats](zarrify/README.md#formats) into a vzip archive in the browser, with an example of each, and opens it in Neuroglancer (a Sentinel-2 product on a map). It also shows the Python script that builds the same hierarchy with refkv. When the browser cannot read the input, the page says why: the server does not allow this site to read it (CORS), it cannot be reached, or it is an `http://` URL read from the `https://` page. For a CORS refusal it points to the Python script, which CORS does not restrict. The demo's code is in [demo/](../demo/), and [js/README.md](../js/README.md) says how to build and serve it.

## Zarrifying image files and stores

refkv **zarrifies** image files and chunked array stores ([the formats](zarrify/README.md#formats)): it presents them as OME-Zarr (a Sentinel-2 SAFE product as GeoZarr), without copying their pixels, through a Rust core ([rust/refkv-core](../rust/refkv-core/)) that runs natively from Python and as WebAssembly in the browser. [zarrify/](zarrify/README.md) lists the formats, each with a page (`formats/<format>/docs/README.md`): who it is for, what you get, and how to run it from Python or in the browser. In Python, `refkv.zarrify.zarrify(location)`, for a local path or a URL (an `s3://`, `gs://` or `az://` one with `registry=`, as for [virtual datasets](virtual-datasets.md)), returns a `refkv.ReferenceStore`, which reads right away, and `store.save_vzip("image.vzip")` writes it as one vzip archive. Without Python, `vzip convert <path or URL> image.vzip` ([rust/refkv-cli](../rust/refkv-cli/), built by `just cli-test`) writes the same archive, byte for byte, with the options and exit statuses of `python -m refkv.zarrify` but its `--layout` (plugins are Python's); its `--format vzip|phkv|hybrid` also writes a standalone phkv store, or a vzip archive that carries one ([spec/bindings/phkv.md](../spec/bindings/phkv.md)), which only `vzip convert` writes. [adding-a-format.md](contributing/adding-a-format.md) is the guide to adding a format: the research, the layout decisions, the files to write, and what went wrong before.

## Installing

`pip install refkv` installs the Python
package's base from PyPI: it reads and writes vzip archives, local or at `http(s)` URLs,
and zarrifies files and stores through refkv's Rust core, which the wheel
holds as the module `refkv._core`. Extras add the rest:
`refkv[zarr]` for `refkv.zarr` and refkv's other codecs,
`refkv[images]` for the JPEG, JPEG 2000 and JPEG XR codecs that
archives of image files use (imagecodecs-zarr's) and the LZW one (refkv's),
`refkv[media]` for the decoders of the `refkv.stream` codec, which reads
zarrified audio and video files (ffmpeg's, through PyAV),
`refkv[precomputed]` for the decoders of the `compresso`, `crackle`, `fpzip`
and `kempressed` encodings of the `refkv.precomputed` codec,
`refkv[virtualizarr]` for virtual datasets from VirtualiZarr (below; refkv
itself does not import xarray), and
`refkv[obstore]` for obstore's `S3Store` and the other cloud stores, to pass
as `registry=` for `s3://`, `gs://` or `az://` sources (`refkv[virtualizarr]`
includes it). `images`, `media` and `precomputed` include `zarr`.

```bash
pip install "refkv[images]"   # zarrify image files and read them with zarr-python
pip install "refkv[media]"    # the same for audio and video files
```

[python/README.md](../python/README.md) lists every extra and the platforms
with wheels (Linux, macOS and Windows, free-threaded CPython included); where
none fits, pip builds refkv from source, which needs a Rust toolchain, such as
[rustup](https://rustup.rs)'s. In a clone, `uv sync` installs refkv from the
clone with every extra, and the repository's test and benchmark tools.

## Virtual datasets from xarray and VirtualiZarr

The Python package `refkv` stores a [VirtualiZarr](https://virtualizarr.readthedocs.io/) virtual dataset, such as many netCDF or HDF5 files concatenated along time with xarray, without copying their data. `refkv.ReferenceStore.from_virtualizarr(vds)` builds a store that `xr.open_zarr(refkv.zarr.store(store))` reads right away, `store.save_vzip("data.vzip")` writes it as one vzip archive, and `xr.open_zarr(refkv.zarr.open("data.vzip"))` reopens it, reading each chunk from the file it came from. [virtual-datasets.md](virtual-datasets.md) walks through it with five years of NOAA sea surface temperature: install, a runnable example ([examples/oisst.py](examples/oisst.py)), scaling up, publishing, private data, and troubleshooting.

## Combining stores

`refkv.compose` builds one store from several without copying data: the planes of a z-stack as one array, tiles as a mosaic, or a fix to one chunk. Each store answers for its bounds, the keys it speaks for; `overlay` and `union` combine stores by them. [combining-stores.md](combining-stores.md) explains bounds and the operators, with a stack, a patch and a deletion.

## A stack of TIFF files

[tiff-stack.md](tiff-stack.md) zarrifies a directory of TIFF files, one per plane, and stacks them into one `(z, y, x)` array saved as a vzip sidecar beside the files, with source URLs relative to the sidecar ([examples/tiff_stack.py](examples/tiff_stack.py)).

[tiff-concat.md](tiff-concat.md) concatenates the same kind of directory into one multi-page TIFF file instead, held as the only key of a vzip sidecar: new IFDs as literal bytes, and every strip and tile as a range of its file, with no Zarr involved ([examples/tiff_concat.py](examples/tiff_concat.py)).

[zarr-to-tiff.md](zarr-to-tiff.md) goes the other way: it presents a Zarr array, v2 or v3, sharded or not, as a TIFF file whose tiles are the array's chunks, held as the only key of a vzip sidecar beside the store. Its IFDs are literal bytes, each tile is a range of a chunk's object, and refkv's description and manifest of the store say where each chunk is and how it is encoded ([examples/zarr_to_tiff.py](examples/zarr_to_tiff.py)).

[python-api.md](python-api.md) lists every public name of the Python package, by module, each with a link to where it is documented.

[manifest-audit.md](manifest-audit.md) audits inputs with DuckDB and polars, from no output at all: each input's manifest, one row per chunk with its place, its codecs and its bytes as ranges of the input's objects, and what a reader of every chunk fetches from each object ([examples/manifest_audit.py](examples/manifest_audit.py)).

[build.md](build.md) builds an output from refkv's IR with `refkv.build`: an input read as `zarrify` reads it, values that name the bytes they read, and `seal`, which checks the output against the sources refkv opened.

[layout-plugins.md](layout-plugins.md) writes the whole output yourself, in a Python package, from what refkv read: an OME-Zarr 0.6 image of a TIFF or an HDF5 file, a TIFF's every page, re-tiled HDF5 datasets, a Zarr v2 hierarchy for xarray; refkv ships these as examples ([refkv.layouts.examples](../python/src/refkv/layouts/examples/)). refkv also has one experimental layout, `refkv.experimental-virtualizarr`, which presents HDF5, netCDF-4, netCDF3, FITS, ENVI, Zarr v2 and zipped Zarr v3 files as VirtualiZarr's parsers do.
