"""How the layout `refkv.virtualizarr` presents a netCDF3 file, as VirtualiZarr 2.8.0's `NetCDF3Parser`
does (`virtualizarr/parsers/netcdf3.py`), with nothing of refkv's own layout: each array's shape,
chunk grid, codecs and chunks from the IR's stored arrays and their units (`refkv.build.stored_array`),
and its type, dimension names and attributes from the parser's description (formats/netcdf3/spec.md §7.7
<https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#77-the-description>).

**netCDF3** (`NetCDF3Parser`): the root, and an array per variable, a fixed-size variable of one
chunk and a record variable of a chunk per record; the attributes, a float attribute's values as
numbers; and a variable's fill value its `_FillValue` in its data type, else zarr-python's
default, 0.

Where `NetCDF3Parser`'s presentation is a defect rather than a contract, the layout decides:

- netCDF3 text that is not UTF-8 is `{"latin1": T}`, as the description gives it
  (spec/conventions.md §6
  <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#6-source-metadata-as-json>), where
  `NetCDF3Parser` writes replacement characters; a dimension's or an attribute's name that is not is
  `T`, where `NetCDF3Parser` fails;
- a variable whose name no Zarr node may have, or that is not UTF-8, is left out, and one named
  `refkv_source`, refkv's own node; of two variables or two attributes of one name, which netCDF
  forbids, the first is kept, where `NetCDF3Parser` keeps the last;
- an attribute named `zarr_conventions` or `refkv_zarrified` is left out: it would declare a
  convention the output does not follow;
- a variable's `_FillValue` xarray's Zarr backend has no form for (no value or several, text, a float that
  is no 64-bit integer on an integer variable, and any on an `NC_CHAR` variable) is left out, where
  `NetCDF3Parser` fails, writes one xarray does not decode, or cuts the float's fraction off;
- where that is so, or an integer `_FillValue` is one the variable's data type does not hold, on
  which `NetCDF3Parser` fails, the variable's fill value is what netCDF reads where nothing was
  written: the `_FillValue` where it is one value of the variable's type, else the type's default
  (netCDF-C's `NC_FILL_*`). An `NC_CHAR` variable's always is;
- a name ends at its first NUL byte, as the description gives it and netCDF-C reads it, where
  `NetCDF3Parser` keeps the NULs; and dimensions of one name are each their own, where it fails or
  gives a variable another dimension's length or name;
- the records of several record variables are as far apart as the variables' padded sizes make them
  (formats/netcdf3/spec.md §7.3
  <https://github.com/d-v-b/refkv/blob/main/formats/netcdf3/spec.md#73-records>), where
  `NetCDF3Parser` sums the header's `vsize`s, which a writer may have set to another number.

A fixed-size variable is one chunk whatever its size, as `NetCDF3Parser`'s is: one longer than the
reader policy's `max_get_bytes` (spec/refkv.md §6.7
<https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>) is read only under a
policy that allows it. A file with a variable to present that the IR gives no units for, past its limits
(spec/stored-array.md §6 <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir>),
is rejected.

Given refkv's own output as a base, `check` would report `copy` at a variable whose chunks, if
it has any, are those of refkv's own output and whose fill value is not."""

import base64
from collections.abc import Mapping
from typing import Any

from refkv.errors import Rejected
from refkv.layouts import dump
from refkv.layouts.virtualizarr._common import _fill_value_coded, _float32, _int_range, _node_name, _nonfinite
from refkv.pipeline.read import Parsed
from refkv.pipeline.stored import stored_array
from refkv.pipeline.values import Written
from refkv.routines.coding import hdf5_value

# each type's Zarr data type, as zarr-python names the numpy type NetCDF3Parser gives it, and netCDF-C's
# default fill value (`netcdf.h`)
TYPES: Mapping[str, tuple[str, int | float]] = {
    "NC_BYTE": ("int8", -127), "NC_SHORT": ("int16", -32767), "NC_INT": ("int32", -2147483647),
    "NC_FLOAT": ("float32", 15.0 * 2**119), "NC_DOUBLE": ("float64", 15.0 * 2**119),
    "NC_UBYTE": ("uint8", 255), "NC_USHORT": ("uint16", 65535), "NC_UINT": ("uint32", 4294967295),
    "NC_INT64": ("int64", -9223372036854775806), "NC_UINT64": ("uint64", 18446744073709551614)}
CHARACTER = {"name": "null_terminated_bytes", "configuration": {"length_bytes": 1}}  # NC_CHAR's data type
FLOAT_SIZES = {"NC_FLOAT": 4, "NC_DOUBLE": 8}
DECLARATIONS = frozenset({"zarr_conventions", "refkv_zarrified"})


def _text(text: str | Mapping[str, str]) -> str:
    """A text value's characters: a string, or `{"latin1": T}`'s `T`."""
    return text if isinstance(text, str) else text["latin1"]


def _value(attribute: Mapping[str, Any]) -> Any:  # noqa: ANN401 (a netCDF value)
    """An attribute's value: integers, floats (the description writes one as formats/hdf5/spec.md §6
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes> does), or text."""
    size = FLOAT_SIZES.get(attribute["type"])
    return attribute["value"] if size is None else hdf5_value(attribute["value"], {"class": "float", "size": size})


def _first(attributes: list[dict[str, Any]]) -> dict[str, dict[str, Any]]:
    """Attributes by name, the first of each, less those that would declare a convention."""
    out: dict[str, dict[str, Any]] = {}
    for a in attributes:
        if _text(a["name"]) not in DECLARATIONS:
            out.setdefault(_text(a["name"]), a)
    return out


def _coded(kind: str, attribute: Mapping[str, Any]) -> object:
    """A variable's `_FillValue` as `NetCDF3Parser` writes the attribute, for a variable of the type
    `kind`: the form xarray's `FillValueCoder` decodes, or None where it has none."""
    if kind == "NC_CHAR" or attribute["type"] == "NC_CHAR" or attribute["count"] != 1:
        return None
    value = _value(attribute)
    if kind not in FLOAT_SIZES and isinstance(value, float) and not (value.is_integer() and -2**63 <= value < 2**64):
        return None
    return _fill_value_coded(value, "float" if kind in FLOAT_SIZES else "integer")


def _fill_value(kind: str, attribute: Mapping[str, Any] | None) -> object:
    """The fill value of a variable of the type `kind` whose `_FillValue` is `attribute`:
    `NetCDF3Parser`'s, or what netCDF reads where the parser fails."""
    if kind == "NC_CHAR":  # one character, which a `null_terminated_bytes` value is the Base64 of
        if attribute is None or attribute["type"] != kind or attribute["count"] != 1:
            return ""
        return base64.standard_b64encode(bytes.fromhex(attribute["data"]).rstrip(b"\0")).decode()
    data_type, default = TYPES[kind]
    if attribute is None:
        return 0.0 if kind in FLOAT_SIZES else 0
    if _coded(kind, attribute) is None:  # not one value of the variable's type, then
        return default
    value = _value(attribute)
    if kind in FLOAT_SIZES:
        # a NaN or an infinity as its text, whatever the option: a Zarr v3 fill value's form
        return _nonfinite(_float32(float(value)) if kind == "NC_FLOAT" else float(value), token=False)
    least, greatest = _int_range(data_type)
    return int(value) if least <= value <= greatest else default


def write(parsed: Parsed, token: bool) -> Written:
    """A netCDF3 file as `NetCDF3Parser` presents it; `token` whether a NaN or infinite attribute
    is a bare JSON token (the option `nonfinite`)."""
    found = parsed.description
    root = {name: _nonfinite(_value(a), token) for name, a in _first(found["attributes"]).items()}
    out = Written({"zarr.json": dump({"zarr_format": 3, "node_type": "group", "attributes": root}, allow_nan=token)})
    # a variable's stored array, by its position in the header's list; one the IR describes past its
    # limits has no grid, and so no units (spec/stored-array.md §6
    # <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir>)
    stored = {a.index: i for i, a in enumerate(parsed.ir.stored_arrays().arrays)
              if a.element == found["elements"]["header"] and a.grid is not None}
    for k, variable in enumerate(found["variables"]):
        name, kind = variable["name"], variable["type"]
        if not isinstance(name, str) or not _node_name(name) or name in ("zarr.json", "refkv_source"):
            continue
        if f"{name}/zarr.json" in out:
            continue
        attributes = _first(variable["attributes"])
        fill = attributes.get("_FillValue")
        values = {n: _coded(kind, a) if a is fill else _nonfinite(_value(a), token) for n, a in attributes.items()}
        if fill is not None and values["_FillValue"] is None:
            del values["_FillValue"]
        if k not in stored:
            raise Rejected(f"the IR does not describe the units of variable {name!r}")
        array = stored_array(
            parsed, stored[k], TYPES[kind][0] if kind in TYPES else CHARACTER,
            endian=None if kind in ("NC_BYTE", "NC_CHAR", "NC_UBYTE") else "big",
            fill_value=_fill_value(kind, fill), attributes=values,
            dimension_names=[_text(found["dimensions"][d]["name"]) for d in variable["dimensions"]])
        out |= array.entries(to=name)
        out[f"{name}/zarr.json"] = dump(array.document(), allow_nan=token)
    return out
