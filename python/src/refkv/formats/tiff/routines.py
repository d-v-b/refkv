"""The TIFF convention's coding routines (`refkv.routines.coding`): the tags of an IFD (`tiff_tags`),
and the data type (`tiff_data_type`), byte order (`tiff_byte_order`) and codecs (`tiff_codecs`)
the TIFF profile writes of its samples. A plugin layout of any profile of the TIFF family (NDPI,
QPTIFF) calls them too."""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from typing import TYPE_CHECKING, Any

from refkv.ir import Kind
from refkv.routines.coding import call

if TYPE_CHECKING:
    from refkv.ir import Value
    from refkv.pipeline.read import Parsed

__all__ = ["tiff_byte_order", "tiff_codecs", "tiff_data_type", "tiff_tags"]

# the tags `tiff_data_type` and `tiff_codecs` read: BitsPerSample, Compression,
# PhotometricInterpretation, FillOrder, SamplesPerPixel, PlanarConfiguration, Predictor,
# SampleFormat, YCbCrSubSampling, and EER's ImageLength, TileWidth, TileLength and bits
_CODING_TAGS = (257, 258, 259, 262, 266, 277, 284, 317, 322, 323, 339, 530, 65007, 65008, 65009)


def _tags_json(tags: Mapping[int, Value | None]) -> dict[str, object]:
    """The coding tags of `tags`, keyed as the core takes them; a tag without a value is left out."""
    out: dict[str, object] = {}
    for tag in _CODING_TAGS:
        value = tags.get(tag)
        if value is not None:
            out[str(tag)] = value
    return out


def tiff_tags(parsed: Parsed, i: int) -> dict[int, Value | None]:
    """The tags of the IFD that is IR element `i` (`ifds/<n>`, `ifds/<n>/subifds/<j>`, an Exif
    IFD) by number, each the IR's value as it is (a count-1 tag a one-item list; a rational a
    pair), `None` for one the IR keeps no value of (text of more than 1024 bytes, a value
    outside the file): only a tag's first entry, which the TIFF profile reads (design/source-models/tiff.md
    <https://github.com/d-v-b/refkv/blob/main/design/source-models/tiff.md#elements>). Raises
    KeyError for an element that is no IFD."""
    ir = parsed.ir
    if not 0 <= i < len(ir):
        raise KeyError(f"no element {i} in the IR")
    while ir.kind(i) == Kind.ALIAS and ir.target(i) >= 0:  # an IFD read twice: its tags are its target's
        i = ir.target(i)
    out: dict[int, Value | None] = {}
    for t in ir.children(i):
        name = ir.name(t)  # `tags/<tag>`, or `tags/<tag>~<k>` for a later entry of it
        if not name.startswith("tags/") or not name[5:].isdigit():
            continue
        value = ir.child(t, "value")
        out[int(name[5:])] = None if value is None else ir.value(value)
    if not out:
        raise KeyError(f"element {i} ({ir.path(i)!r}) is not an IFD of the IR: it has no tags")
    return out


def tiff_data_type(tags: Mapping[int, Value | None]) -> str:
    """The data type of an IFD's samples, from SampleFormat and BitsPerSample (formats/tiff/spec.md
    §4.3 <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#43-data-types-and-codecs>):
    packed samples, of 1 or 12 bits, held in the smallest type that takes them."""
    return str(call("tiff_data_type", tags=_tags_json(tags)))


def tiff_byte_order(parsed: Parsed, i: int) -> bool:
    """Whether the TIFF file that holds IR element `i` (an IFD, say) is little-endian (`II`): its
    header's byte order, the file's own for a file of a set read as a store."""
    ir = parsed.ir
    at = i
    while at > 0 and ir.kind(at) != Kind.OBJECT:
        at = ir.parent(at)
    header = ir.child(at, "header") if at >= 0 else None
    order = ir.child(header, "byte_order") if header is not None else None
    if order is None:
        raise KeyError(f"element {i} ({ir.path(i)!r}) is in no TIFF file the IR has a header of")
    return ir.value(order) == "II"


def tiff_codecs(tags: Mapping[int, Value | None], *, little_endian: bool, x_axis: int,
                row_length: int, chunk_shape: Sequence[int] | None = None) -> list[dict[str, Any]]:
    """The codecs of an IFD's chunks after any `transpose`, as the TIFF profile writes them
    (formats/tiff/spec.md §4.3
    <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#43-data-types-and-codecs>),
    the tags checked as the profile checks them: `x_axis` the index of `x` in a chunk as stored
    (1 for interleaved RGB, stored `(y, x, s)`), `row_length` the samples of a stored row of a
    chunk (its width, times SamplesPerPixel when interleaved), which packed samples need, and
    `chunk_shape` its `[rows, columns]`, which EER's codec needs (NoCodec for EER without it)."""
    return list(call("tiff_codecs", tags=_tags_json(tags), little_endian=little_endian, x_axis=x_axis,
                      row_length=row_length, chunk_shape=None if chunk_shape is None else list(chunk_shape)))
