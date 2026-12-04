"""The start of a TIFF file, written: its header and IFDs, which a caller follows with the strips and
tiles the IFDs point at, wherever they come from (a range of another file, in a reference).

`head` writes the header and then each IFD in turn, each followed by those of its values that do
not fit in its entries, and chains the IFDs in order. Its length depends only on the IFDs' entries
and their values' lengths, never on the values, so a caller learns where the data starts by writing
it once with any offsets of the right length (`head(...)` with zeros, say), then writes it again
with the offsets of the data placed there. `entry` packs an entry's values.
"""

from __future__ import annotations

import struct
from collections.abc import Sequence
from typing import Literal

__all__ = ["Entry", "entry", "head"]

Entry = tuple[int, int, int, bytes]
"""An IFD entry: its tag, its field type, the number of values, and the values' bytes in the file's byte
order, as the TIFF specification stores them (an ASCII value with its NUL)."""

Order = Literal["<", ">"]

# the struct format of one value of each type: BYTE, ASCII, SHORT, LONG, RATIONAL, SBYTE, UNDEFINED,
# SSHORT, SLONG, SRATIONAL, FLOAT, DOUBLE, IFD, and BigTIFF's LONG8, SLONG8 and IFD8
_FORMATS = {1: "B", 2: "B", 3: "H", 4: "I", 5: "2I", 6: "b", 7: "B", 8: "h", 9: "i", 10: "2i",
            11: "f", 12: "d", 13: "I", 16: "Q", 17: "q", 18: "Q"}
_BIG_ONLY = {16, 17, 18}
_BYTES = {1, 2, 6, 7}
_RATIONALS = {5, 10}


def entry(tag: int, kind: int, values: Sequence[int | float] | bytes, order: Order) -> Entry:
    """The entry of `tag` of TIFF field type `kind`, its `values` packed in byte order `order`:
    numbers (a RATIONAL's or SRATIONAL's as numerator, denominator, numerator...), or the bytes of a
    BYTE, ASCII, SBYTE or UNDEFINED value as they are (an ASCII value's NUL included). Raises
    ValueError for an unknown type, no values, bytes for a type of numbers wider than a byte, or a
    rational value of an odd number of numbers; struct.error for a number its type cannot hold."""
    if kind not in _FORMATS:
        raise ValueError(f"tag {tag}: no TIFF field type {kind}")
    if not values:
        raise ValueError(f"tag {tag}: no values")
    if isinstance(values, bytes):
        if kind not in _BYTES:
            raise ValueError(f"tag {tag}: bytes for field type {kind}, whose values are wider than a byte")
        return tag, kind, len(values), values
    per = 2 if kind in _RATIONALS else 1
    if len(values) % per:
        raise ValueError(f"tag {tag}: a rational value of an odd number of numbers, {len(values)}")
    n = len(values) // per
    # a rational is two numbers of its format's last character, a pair
    return tag, kind, n, struct.pack(f"{order}{len(values)}{_FORMATS[kind][-1]}", *values)


def _size(kind: int) -> int:
    """The bytes of one value of field type `kind`."""
    return struct.calcsize("<" + _FORMATS[kind])


def head(pages: Sequence[Sequence[Entry]], order: Order, big: bool = False) -> bytes:
    """A TIFF file's header and the IFDs of `pages`, in order, each IFD followed by those of its
    values that do not fit in an entry (each on a word boundary): a classic TIFF, or a BigTIFF if
    `big`, in byte order `order` (`<` little-endian, `>` big-endian). An IFD's entries go in order
    of their tags, those of one tag in the order given (a file may repeat a tag, as tifffile does
    ImageDescription, and copying its entries keeps them). The entries' values are copied as they
    are, so they must be in byte order `order`, and the offsets among them are the caller's: this
    writes only the offsets of the IFDs and of their values.

    Raises ValueError for a byte order not `<` or `>`, no pages, a page of no entries, an entry of
    an unknown type or whose count and type do not give its value's length, a BigTIFF type in a
    classic TIFF, or a classic TIFF head of 4 GiB or more."""
    if order not in ("<", ">"):
        raise ValueError(f"byte order {order!r}, not '<' or '>'")
    if not pages:
        raise ValueError("a TIFF file has at least one IFD")
    # classic: an 8-byte header, a 2-byte entry count, 12-byte entries and a 4-byte next offset;
    # BigTIFF: a 16-byte header, an 8-byte count, 20-byte entries and an 8-byte next offset
    start, count, width, offset = (16, "Q", 20, "Q") if big else (8, "H", 12, "I")
    inline = struct.calcsize(offset)
    sorted_pages = []
    for k, page in enumerate(pages):
        if not page:
            raise ValueError(f"IFD {k}: an IFD has at least one entry")
        entries = sorted(page, key=lambda e: e[0])
        for tag, kind, n, value in entries:
            if kind not in _FORMATS:
                raise ValueError(f"IFD {k}, tag {tag}: no TIFF field type {kind}")
            if kind in _BIG_ONLY and not big:
                raise ValueError(f"IFD {k}, tag {tag}: field type {kind} is BigTIFF's, not a classic TIFF's")
            if len(value) != n * _size(kind):
                raise ValueError(f"IFD {k}, tag {tag}: {n} values of field type {kind} are "
                                 f"{n * _size(kind)} bytes, not {len(value)}")
        sorted_pages.append(entries)

    def length(entries: list[Entry]) -> int:
        """An IFD's bytes and its values'."""
        values = sum(len(v) + len(v) % 2 for *_, v in entries if len(v) > inline)
        return struct.calcsize(count) + width * len(entries) + inline + values

    ifd_at = [start]
    for entries in sorted_pages:
        ifd_at.append(ifd_at[-1] + length(entries))
    if not big and ifd_at[-1] >= 2**32:
        raise ValueError(f"the header and IFDs are {ifd_at[-1]} bytes, which a classic TIFF cannot hold")

    out = bytearray(b"II" if order == "<" else b"MM")
    # BigTIFF's version, 43, then the size of an offset and a reserved 0; a classic TIFF's, 42
    out += struct.pack(f"{order}HHHQ", 43, 8, 0, ifd_at[0]) if big else struct.pack(f"{order}HI", 42, ifd_at[0])
    for k, entries in enumerate(sorted_pages):
        values_at = ifd_at[k] + struct.calcsize(count) + width * len(entries) + inline
        ifd, values = bytearray(struct.pack(order + count, len(entries))), bytearray()
        for tag, kind, n, value in entries:
            if len(value) <= inline:
                field = value.ljust(inline, b"\0")  # a value that fits is stored in the entry, left-justified
            else:
                field = struct.pack(order + offset, values_at + len(values))
                values += value + b"\0" * (len(value) % 2)
            ifd += struct.pack(f"{order}HH{offset}", tag, kind, n) + field
        ifd += struct.pack(order + offset, ifd_at[k + 1] if k + 1 < len(sorted_pages) else 0)
        out += ifd + values
    return bytes(out)
