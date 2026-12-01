"""The DICOM convention's coding routine (`refkv.routines.coding`): `dicom_codecs`, the codec the
DICOM profile writes of a frame."""

from __future__ import annotations

from typing import Any

from refkv.routines.coding import call

__all__ = ["dicom_codecs"]


def dicom_codecs(transfer_syntax: str, data_type: str, *, samples: int) -> list[dict[str, Any]]:
    """The codec of a DICOM frame after any `transpose` (which 3 interleaved samples take, but
    for RLE, whose frames decode to planar ones), by its Transfer Syntax UID, for samples of
    `data_type`, in the transfer syntax's byte order (formats/dicom/spec.md §2.1
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#21-transfer-syntax>)."""
    return list(call("dicom_codecs", transfer_syntax=transfer_syntax, data_type=data_type, samples=samples))
