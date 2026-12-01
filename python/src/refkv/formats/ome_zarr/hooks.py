"""The OME-Zarr 0.4 profile's hooks into shared code (`refkv._modules.format_hooks`)."""

from __future__ import annotations

from refkv.errors import Rejected

__all__ = ["named_store"]


def named_store(named: str, decided: str) -> None:
    """Refuses a store named as the OME-Zarr 0.4 profile (`named`) whose run decided another
    profile (`decided`): the core's Zarr v2 store format runs it, and decides between Zarr v2 and
    OME-Zarr 0.4 (formats/ome-zarr/spec.md)."""
    if named == "ome-zarr" and decided != "ome-zarr":
        raise Rejected("not an OME-Zarr 0.4 store: the Zarr v2 store format found no OME-NGFF 0.4 "
                       "image, plate or bioformats2raw layout at its root")
