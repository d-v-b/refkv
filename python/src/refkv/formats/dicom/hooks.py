"""The DICOM profile's hooks into shared code (`refkv._modules.format_hooks`)."""

from __future__ import annotations

from collections.abc import Iterable

__all__ = ["store_profile"]


def store_profile(keys: Iterable[str]) -> str | None:
    """The store profile a store's keys select where the core's rule selects none
    (`refkv.host.stores.choose_profile`): the DICOM profile's store form, which the core does not
    run, for a store with a key that ends in `.dcm` (spec/zarrify/dicom.md §9
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/dicom.md#9-the-store-form>)."""
    return "dicom" if any(k.endswith(".dcm") for k in keys) else None
