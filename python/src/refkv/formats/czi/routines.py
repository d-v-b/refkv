"""The CZI convention's coding routine (`refkv.routines.coding`): `czi_codecs`, the codecs the CZI
profile writes of a subblock form."""

from __future__ import annotations

from typing import Any

from refkv.routines.coding import call

__all__ = ["czi_codecs"]


def czi_codecs(pixel_type: int, compression: int, *, flag: bool) -> list[dict[str, Any]]:
    """The codecs of a CZI subblock form after any `transpose` (formats/czi/spec.md §3.1
    <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#31-pixel-types-and-codecs>):
    `flag` is Zstd1's hi-lo packing, or a JpgFile stream's being lossless, which the subblock's data
    tells and the description's `stream` records."""
    return list(call("czi_codecs", pixel_type=pixel_type, compression=compression, flag=flag))
