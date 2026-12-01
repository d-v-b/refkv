"""The NumPy convention's coding routine (`refkv.routines.coding`): `npy_array_type`, what an NPY
header declares of its array, as the NumPy profile reads it."""

from __future__ import annotations

from typing import Any

from refkv.routines.coding import call

__all__ = ["npy_array_type"]


def npy_array_type(header: str) -> dict[str, Any]:
    """What an NPY header declares of its array, as the NumPy profile reads it (spec/zarrify/npy.md
    §3 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/npy.md#3-data-types>), `header` the
    header's text (a `refkv.build.Parsed`'s description gives each presented array's):

    - `data_type` and `fill_value`: the Zarr v3 data type its `descr` is presented as, and that
      type's fill value;
    - `endian`: `"little"`, `"big"`, or None for a type of no byte order, as the `bytes` codec
      takes it;
    - `item_size`: the bytes of one element as stored; `trailing`: the length of the trailing
      axis of bytes that the profile presents a `|S<n>` or `|V<n>` type with (its data type is
      then `uint8`), else None;
    - `fortran_order` and `shape`: the header's.

    A structure of scalar fields is presented, as a `struct` data type whose `fill_value` is an
    object. Raises `NoCodec` for a `descr` the profile does not present (an object array's, a
    long double's, a structure with a padding field, a field of shape or a string field), and
    ValueError for text that is no NPY header."""
    return dict(call("npy_array_type", header=header))
