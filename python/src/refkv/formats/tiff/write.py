"""The start of a TIFF file, written: its header and IFDs, which a caller follows with the strips and
tiles the IFDs point at, wherever they come from (a range of another file, in a reference).

`head` writes the header and then each IFD in turn, each followed by those of its values that do
not fit in its entries, and chains the IFDs in order. Its length depends only on the IFDs' entries
and their values' lengths, never on the values, so a caller learns where the data starts by writing
it once with any offsets of the right length (`head(...)` with zeros, say), then writes it again
with the offsets of the data placed there. `entry` packs an entry's values.
"""

from __future__ import annotations

import operator
import struct
from collections.abc import Sequence
from typing import Literal

__all__ = ["Entry", "entry", "head"]

Entry = tuple[int, int, int, bytes]
"""An IFD entry: its tag, its field type, the number of values, and the values' bytes in the file's
byte order, as the TIFF specification stores them (an ASCII value with its NUL)."""

Order = Literal["<", ">"]

# the struct format of one value of each type: BYTE, ASCII, SHORT, LONG, RATIONAL, SBYTE, UNDEFINED,
# SSHORT, SLONG, SRATIONAL, FLOAT, DOUBLE, IFD, and BigTIFF's LONG8, SLONG8 and IFD8
_FORMATS = {1: "B", 2: "B", 3: "H", 4: "I", 5: "2I", 6: "b", 7: "B", 8: "h", 9: "i", 10: "2i",
            11: "f", 12: "d", 13: "I", 16: "Q", 17: "q", 18: "Q"}
_BIG_ONLY = {16, 17, 18}
_BYTES = {1, 2, 6, 7}
_RATIONALS = {5, 10}


def _integer(x: int, what: str) -> int:
    """`x` as an int; ValueError for what is no integer (a float, say), whatever its annotation."""
    try:
        return operator.index(x)
    except TypeError:
        raise ValueError(f"{what} {x!r}, not an integer") from None


def _check(order: str, tag: int, kind: int, where: str) -> tuple[int, int]:
    """`tag` and `kind` as ints; ValueError for a byte order not `<` or `>`, a tag that is no
    integer or that no entry can hold, or a type that is no integer or is unknown."""
    if order not in ("<", ">"):
        raise ValueError(f"byte order {order!r}, not '<' or '>'")
    tag = _integer(tag, f"{where}tag")
    if not 0 <= tag <= 0xFFFF:
        raise ValueError(f"{where}tag {tag}: a tag is 0 to 65535")
    kind = _integer(kind, f"{where}tag {tag}: field type")
    if kind not in _FORMATS:
        raise ValueError(f"{where}tag {tag}: no TIFF field type {kind}")
    return tag, kind


def entry(tag: int, kind: int, values: Sequence[int | float] | bytes | bytearray | memoryview,
          order: Order) -> Entry:
    """The entry of `tag` of TIFF field type `kind`, its `values` packed in byte order `order`:
    numbers (a RATIONAL's or SRATIONAL's as numerator, denominator, numerator...), or the bytes of a
    BYTE, ASCII, SBYTE or UNDEFINED value as they are (an ASCII value's NUL included). No values
    give an entry of count 0. Raises ValueError for a byte order not `<` or `>`, a tag that is no
    integer or is outside 0 to 65535, an unknown type, bytes for a type of numbers wider than a
    byte, a rational value of an odd number of numbers, or a number its type cannot hold."""
    tag, kind = _check(order, tag, kind, "")
    if isinstance(values, bytes | bytearray | memoryview):
        if kind not in _BYTES:
            raise ValueError(f"tag {tag}: bytes for field type {kind}, whose values are wider than a byte")
        raw = bytes(values)  # a memoryview's len() counts its items, not its bytes
        return tag, kind, len(raw), raw
    per = 2 if kind in _RATIONALS else 1
    if len(values) % per:
        raise ValueError(f"tag {tag}: a rational value of an odd number of numbers, {len(values)}")
    try:  # a rational is two numbers of its format's last character, a pair
        packed = struct.pack(f"{order}{len(values)}{_FORMATS[kind][-1]}", *values)
    except (struct.error, OverflowError) as e:
        raise ValueError(f"tag {tag}: a value field type {kind} cannot hold: {e}") from e
    return tag, kind, len(values) // per, packed


def _size(fmt: str) -> int:
    """The bytes of `fmt`, standard sizes."""
    return struct.calcsize("<" + fmt)


def head(pages: Sequence[Sequence[Entry]], order: Order, big: bool = False) -> bytes:
    """A TIFF file's header and the IFDs of `pages`, in order, each IFD followed by those of its
    values that do not fit in an entry (each on a word boundary): a classic TIFF, or a BigTIFF if
    `big`, in byte order `order` (`<` little-endian, `>` big-endian). An IFD's entries go in order
    of their tags, those of one tag in the order given (a file may repeat a tag, as tifffile does
    ImageDescription, and copying its entries keeps them). The entries' values are copied as they
    are, so they must be in byte order `order`, and the offsets among them are the caller's: this
    writes only the offsets of the IFDs and of their values.

    An entry's value is bytes, or any other buffer, whose bytes are copied.

    Raises ValueError for a byte order not `<` or `>`, no pages, a page of no entries or of more
    entries than its IFD's count holds (65535 in a classic TIFF), an entry of a tag that is no
    integer or is outside 0 to 65535, of an unknown type, of a count that is no integer or that its
    field cannot hold, of a value that is no buffer, or whose count and type do not give its
    value's length, a BigTIFF type in a classic TIFF, or a classic TIFF head of 4 GiB or more."""
    if order not in ("<", ">"):
        raise ValueError(f"byte order {order!r}, not '<' or '>'")
    if not pages:
        raise ValueError("a TIFF file has at least one IFD")
    # classic: an 8-byte header, a 2-byte entry count, 12-byte entries and a 4-byte next offset;
    # BigTIFF: a 16-byte header, an 8-byte count, 20-byte entries and an 8-byte next offset
    start, count, width, offset = (16, "Q", 20, "Q") if big else (8, "H", 12, "I")
    inline = _size(offset)
    sorted_pages: list[list[Entry]] = []
    for k, page in enumerate(pages):
        if not page:
            raise ValueError(f"IFD {k}: an IFD has at least one entry")
        if len(page) >= 1 << (8 * _size(count)):
            raise ValueError(f"IFD {k}: {len(page)} entries, more than its entry count can hold")
        entries: list[Entry] = []
        for given_tag, given_kind, given, buffer in page:
            tag, kind = _check(order, given_tag, given_kind, f"IFD {k}, ")
            n = _integer(given, f"IFD {k}, tag {tag}: count")
            try:  # another buffer's bytes, which its len() may not count
                view = memoryview(buffer)
            except TypeError:
                raise ValueError(f"IFD {k}, tag {tag}: a value of {type(buffer).__name__}, not bytes") from None
            if "O" in view.format:  # an array of objects, whose bytes are pointers
                raise ValueError(f"IFD {k}, tag {tag}: a value of objects, not bytes")
            value = buffer if isinstance(buffer, bytes) else view.tobytes()
            if kind in _BIG_ONLY and not big:
                raise ValueError(f"IFD {k}, tag {tag}: field type {kind} is BigTIFF's, not a classic TIFF's")
            if not 0 <= n < 1 << (8 * inline):
                raise ValueError(f"IFD {k}, tag {tag}: a count of {n}, which its field cannot hold")
            if len(value) != n * _size(_FORMATS[kind]):
                raise ValueError(f"IFD {k}, tag {tag}: {n} values of field type {kind} are "
                                 f"{n * _size(_FORMATS[kind])} bytes, not {len(value)}")
            entries.append((tag, kind, n, value))
        sorted_pages.append(sorted(entries, key=lambda e: e[0]))  # stable: a repeated tag keeps its order

    def length(entries: list[Entry]) -> int:
        """An IFD's bytes and its values'."""
        values = sum(len(v) + len(v) % 2 for *_, v in entries if len(v) > inline)
        return _size(count) + width * len(entries) + inline + values

    ifd_at = [start]
    for entries in sorted_pages:
        ifd_at.append(ifd_at[-1] + length(entries))
    if not big and ifd_at[-1] >= 2**32:
        raise ValueError(f"the header and IFDs are {ifd_at[-1]} bytes, which a classic TIFF cannot hold")

    out = bytearray(b"II" if order == "<" else b"MM")
    # BigTIFF's version, 43, then the size of an offset and a reserved 0; a classic TIFF's, 42
    out += struct.pack(f"{order}HHHQ", 43, 8, 0, ifd_at[0]) if big else struct.pack(f"{order}HI", 42, ifd_at[0])
    for k, entries in enumerate(sorted_pages):
        values_at = ifd_at[k] + _size(count) + width * len(entries) + inline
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
