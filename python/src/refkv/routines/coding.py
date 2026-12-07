"""How a format's coding parameters become the Zarr codecs and data type its profile writes
(spec/layout.md <https://github.com/d-v-b/refkv/blob/main/spec/layout.md>), for a layout
plugin that builds an array the base does not present, from the IR: what the formats' coding
routines share. Each format's own are its routines (`refkv.formats.<m>.routines`, which
`refkv.routines` and `refkv.build` export too): `tiff_codecs`, `czi_codecs`, `npy_array_type`, ...
Each routine is a binding of the function the built-in profiles themselves call
(rust/refkv-core/src/project/routines.rs), so a plugin and refkv cannot disagree; each returns Zarr v3 JSON
values (codecs as `dict`s, a data type as a `str`), and raises `NoCodec` for parameters the format's
section rejects.

A codec chain starts after any `transpose`, which is the array's, and so the plugin's.

    from refkv.formats.tiff.routines import tiff_codecs, tiff_data_type, tiff_tags

    tags = tiff_tags(parsed, parsed.ir.at("ifds/1"))
    data_type = tiff_data_type(tags)
    codecs = tiff_codecs(tags, little_endian=True, x_axis=1, row_length=width)
"""

from __future__ import annotations

import json
import math
import struct
from collections.abc import Mapping
from typing import Any

from refkv import _core, _json

__all__ = ["NoCodec", "gzip_codecs", "hdf5_value"]

# No codec undoes the coding parameters given: the format's section rejects them, naming them (a
# ValueError; a plugin turns it into refkv.zarrify.Rejected).
NoCodec = _core.NoCodec
# the text that formats/hdf5/spec.md §6
# <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes> gives a float JSON has no number for
_NONFINITE = {"NaN": math.nan, "Infinity": math.inf, "-Infinity": -math.inf}


def call(name: str, **params: object) -> Any:  # noqa: ANN401 (the JSON the core gives)
    """The coding routine `name` of the core, given `params`: what each format's routines call."""
    return json.loads(_core.coding(name, json.dumps(params)))


def gzip_codecs(skip: int, level: int) -> list[dict[str, Any]]:
    """The codecs after `bytes` of a chunk that is a gzip stream (they are bytes-to-bytes: an
    array's chain is `bytes` and then these): `gzip` of compression level `level` (the NRRD
    profile's 1, the others' 6), after `refkv.skip` of the first `skip` bytes of the inflated
    stream when `skip` is not 0 (a NumPy file's preamble and header; formats/npy/spec.md §4.4
    <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#44-the-refkvskip-codec>)."""
    return list(call("gzip_codecs", skip=skip, level=level))


def hdf5_value(value: object, datatype: Mapping[str, Any] | None) -> object:
    """An HDF5 attribute's value (or any float value written as the HDF5 profile writes them,
    such as a netCDF3 attribute's) as the base writes it (formats/hdf5/spec.md §6
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>), its encodings
    undone by its described datatype (§7.2
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#72-datasets>): a float value
    (`"NaN"`, `"Infinity"`, a NaN's or −0's bits in hex) as a Python float, a string that is not
    UTF-8 (`{"latin1": T}`) as `T`, its bytes read as Latin-1, a compound's members each by
    theirs; an integer is one already, exact whatever its magnitude. ValueError for a value its
    datatype does not take. It is made a level at a time (`refkv._json.rebuild`)."""
    return _json.rebuild(value, datatype, _hdf5_step)


def _hdf5_step(value: object, datatype: Mapping[str, Any] | None) -> _json.Step:
    if not datatype:
        return None, value
    if isinstance(value, list):
        return list, [(v, datatype) for v in value]
    kind = datatype.get("class")
    if kind == "float" and isinstance(value, str):
        if value in _NONFINITE:
            return None, _NONFINITE[value]
        size = int(datatype.get("size", 8))
        if value.startswith("0x") and len(value) == 2 + 2 * size and size in (2, 4, 8):
            return None, struct.unpack(">" + {2: "e", 4: "f", 8: "d"}[size], int(value, 16).to_bytes(size, "big"))[0]
        raise ValueError(f"{value!r} is not a float value of hdf5.md §6 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>")
    if kind in ("string", "vlen_string") and isinstance(value, dict) and set(value) == {"latin1"}:
        # text that is not UTF-8, each byte its Latin-1 character (spec/conventions.md §6
        # <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#6-source-metadata-as-json>)
        return None, str(value["latin1"])
    if kind == "compound" and isinstance(value, dict):
        members = {m.get("name"): m.get("datatype") for m in datatype.get("members", []) if isinstance(m, dict)}
        return dict, [(k, v, members.get(k)) for k, v in value.items()]
    return None, value
