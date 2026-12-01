"""Zarr v3 codecs needed to read zarrified files and stores, which neither zarr-python nor
imagecodecs-zarr (the `images` extra) provides, and which several formats' archives name: one
module per codec, named for it, each of which registers its codec with zarr when it is imported. A
codec of one format's alone is its package's `codecs` module (`refkv.formats.<m>.codecs`). A
module whose name starts with `_` holds what codecs share.

Importing this package imports none of them, so that it imports no zarr: `refkv.zarr` imports
them all, this package's and each format's, found by discovery. zarr also finds each one by name,
without `refkv.zarr` being imported first, through the `zarr.codecs` entry points of
python/pyproject.toml, which spec/tools/profiles.py writes from each module's `register_codec` call,
wherever it is (`just profiles`; `just sections` fails until they are written). Each codec's module
imports `refkv.zarr`, so that loading one registers refkv's data types and the other codecs, and
turns on zarr's `array.rectilinear_chunks` (so loading a format's codec loads every format's: a codec
module does nothing on import but define and register its codec); zarr checks an array's chunk grid before it loads its
codecs, so a reader of a rectilinear array sets that flag before opening it
(docs/zarrify/README.md).
"""
