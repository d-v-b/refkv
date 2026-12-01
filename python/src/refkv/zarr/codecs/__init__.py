"""Zarr v3 codecs needed to read zarrified files and stores, which neither zarr-python nor
imagecodecs-zarr (the `images` extra) provides: one module per codec, named for it, each of
which registers its codec with zarr when it is imported (a format that brings a codec of its own
brings it as its package's `codecs` module). Importing this package imports them all, and each
format's, found by discovery; a module whose name starts with `_` holds what codecs share.

zarr also finds each one by name, without this package being imported first, through the
`zarr.codecs` entry points of python/pyproject.toml, which spec/tools/profiles.py writes from each
module's `register_codec` call (`just profiles`; `just sections` fails until they are written). Loading
one imports `refkv.zarr`, whose import turns on zarr's `array.rectilinear_chunks`; zarr checks
an array's chunk grid before it loads its codecs, so a reader of a rectilinear array sets that
flag before opening it (docs/zarrify/README.md).
"""

from __future__ import annotations

from refkv._modules import format_modules, submodules

submodules(__name__, __path__)
format_modules("codecs")  # each format's own codec, in its package (`refkv.formats.<m>.codecs`)
