"""The VSI convention's coding routine (`refkv.routines.coding`): `vsi_codecs`, the codec the VSI
profile writes of a tile file"s tiles."""

from __future__ import annotations

from typing import Any

from refkv.routines.coding import call

__all__ = ["vsi_codecs"]


def vsi_codecs(codec: str, item_size: int) -> list[dict[str, Any]]:
    """The codec of a VSI tile file's tiles after any `transpose`, by its name (`raw`, `jpeg`,
    `jpeg2000`, `ljpeg`, `png`, `bmp`; spec/zarrify/vsi.md §4.1
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/vsi.md#41-the-pyramid>), for samples
    of `item_size` bytes."""
    return list(call("vsi_codecs", codec=codec, item_size=item_size))
