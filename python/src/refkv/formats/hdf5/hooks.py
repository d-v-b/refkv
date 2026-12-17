"""The HDF5 profile's hooks into shared code (`refkv._modules.format_hooks`).

A zarrified HDF5 file's float attribute is a float value, Zarr v3's fill value encoding, which a
reader decodes by the datatype the node's source metadata records (formats/hdf5/spec.md §6
<https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>): a NaN, an infinity
or −0 is a string in the archive, such as `"NaN"`. `refkv.zarr`'s store decodes them, and serves
each as the float zarr-python and hdmf-zarr write (the literal `NaN`), so that pynwb's `NWBZarrIO`
reads a `rate` of NaN as a number; a string attribute `"NaN"` stays a string."""

from __future__ import annotations

import math
import string
import struct
from typing import TYPE_CHECKING

from refkv import _json

if TYPE_CHECKING:
    from refkv._narrow import JSON

__all__ = ["zarr_document"]

_NONFINITE = {"NaN": math.nan, "Infinity": math.inf, "-Infinity": -math.inf}
_FORMATS = {2: ">e", 4: ">f", 8: ">d"}  # a float of each size, from its bits


def _float_value(value: str, size: JSON) -> JSON:
    """A float value of `size` bytes that is a string, decoded: `"NaN"`, `"Infinity"`,
    `"-Infinity"`, or `"0x"` and the float's bits in hex (−0, or a NaN with other bits). Any
    other string is returned as it is. A NaN's bits do not reach zarr-python: the JSON it
    parses has the one literal `NaN`."""
    if value in _NONFINITE:
        return _NONFINITE[value]
    digits = value[2:]
    if (value.startswith("0x") and isinstance(size, int) and size in _FORMATS and len(digits) == 2 * size
            and all(c in string.hexdigits for c in digits)):
        return struct.unpack(_FORMATS[size], bytes.fromhex(digits))[0]
    return value


def _floats(value: JSON, datatype: JSON) -> JSON:
    """An HDF5 attribute's JSON value with each float of `datatype` (its described datatype)
    that is a string decoded, in nested arrays and compounds' members, a level at a time
    (`refkv._json.rebuild`)."""
    return _json.rebuild(value, datatype, _floats_step)


def _floats_step(value: JSON, datatype: JSON) -> _json.Step:
    if not isinstance(datatype, dict):
        return None, value
    if isinstance(value, list):
        return list, [(v, datatype) for v in value]
    if datatype.get("class") == "float" and isinstance(value, str):
        return None, _float_value(value, datatype.get("size"))
    if datatype.get("class") == "compound" and isinstance(value, dict):
        listed = datatype.get("members")
        members = {name: m.get("datatype") for m in listed if isinstance(m, dict)
                   and isinstance(name := m.get("name"), str)} if isinstance(listed, list) else {}
        return dict, [(k, v, members.get(k)) for k, v in value.items()]
    return None, value


def zarr_document(document: bytes) -> bytes:
    """A node's zarr.json as `refkv.zarr`'s store serves it (its `zarr_document` hook): with the HDF5
    profile's float attributes that are strings in the archive (formats/hdf5/spec.md §6
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>) decoded,
    written as Python's `json` writes a float: `NaN`, `Infinity`, `-Infinity` and `-0.0`,
    which zarr-python reads as floats. The node's `refkv_zarrified.hdf5.attributes`, each
    attribute's datatype, tells a float's `"NaN"` from a string's. Any other document is
    returned as it is."""
    if b"refkv_zarrified" not in document or not any(s in document for s in (b'"NaN"', b'Infinity"', b'"0x')):
        return document
    try:
        meta = _json.loads(document)
        attributes = meta["attributes"]
        datatypes = attributes["refkv_zarrified"]["hdf5"]["attributes"]
    except (ValueError, KeyError, TypeError):
        return document
    if not isinstance(attributes, dict) or not isinstance(datatypes, dict):
        return document
    meta["attributes"] = {k: _floats(v, datatypes.get(k)) for k, v in attributes.items()}
    return _json.dumps(meta, ensure_ascii=False, separators=(",", ":")).encode()
