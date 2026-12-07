"""Inputs of the cases of formats/qptiff/tests/budgets.json that no fixture is: each function writes
its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`make`); the private ones are their helpers."""

import struct
from pathlib import Path

import numpy as np
import tifffile

DESCRIPTION = (
    '<?xml version="1.0" encoding="utf-16"?>\n<PerkinElmer-QPI-ImageDescription>\n'
    "  <DescriptionVersion>2</DescriptionVersion>\n  <ImageType>FullResolution</ImageType>\n"
    "  <Name>DAPI</Name>\n</PerkinElmer-QPI-ImageDescription>"
)


def pointers(directory: Path) -> Path:
    """A QPTIFF of one fluorescence channel whose IFD has one SubIFD, an IFD 1 level below the main
    chain, and a private tag of field type IFD whose offset, 1, is in the header: an offset tried
    that leads to no IFD. The profile reads both for the IR alone."""
    path = directory / "pointers.qptiff"
    pixels = np.arange(32 * 32, dtype=np.uint8).reshape(32, 32)
    with tifffile.TiffWriter(path) as tif:
        tif.write(pixels, photometric="minisblack", tile=(16, 16), software="PerkinElmer-QPI", metadata=None,
                  description=DESCRIPTION, subifds=1, extratags=[(50001, 13, 1, 1, True)])
        tif.write(pixels[::2, ::2], photometric="minisblack", tile=(16, 16), metadata=None)
    return path


def _one_channel(path: Path, data: np.ndarray, **kw) -> bytearray:
    """The bytes of a QPTIFF of one fluorescence channel, `data`, written as tifffile writes it with `kw`."""
    tifffile.imwrite(path, data, photometric="minisblack", software="PerkinElmer-QPI", metadata=None,
                     description=DESCRIPTION, **kw)
    return bytearray(path.read_bytes())


def _ifd(buf: bytearray, entries: list[tuple[int, int, int, int]]) -> int:
    """An IFD of `entries` (tag, type, count, value held in the entry), appended to the classic
    little-endian TIFF `buf` at an even offset, with no IFD after it: its offset."""
    buf += bytes(len(buf) % 2)
    at = len(buf)
    buf += struct.pack("<H", len(entries)) + b"".join(struct.pack("<HHII", *e) for e in entries) + bytes(4)
    return at


def _with_pointer(directory: Path, name: str, count: int, value) -> Path:
    """A QPTIFF of one fluorescence channel whose IFD has a private tag of field type IFD (50001) of
    `count` values, at the offset `value(buf)` gives once it has appended what they lead to."""
    path = directory / name
    pixels = np.arange(32 * 32, dtype=np.uint8).reshape(32, 32)
    buf = _one_channel(path, pixels, tile=(16, 16), extratags=[(50001, 13, 1, 0, True)])
    with tifffile.TiffFile(path) as tif:
        entry = tif.pages.first.tags[50001].offset
    struct.pack_into("<HII", buf, entry + 2, 13, count, value(buf))
    path.write_bytes(bytes(buf))
    return path


def pointers_5_deep(directory: Path) -> Path:
    """A QPTIFF of one fluorescence channel whose IFD's private tag of field type IFD leads to an IFD
    whose own leads to another, and so on, 5 levels below the main chain: past `qptiff.max_depth`'s
    default, 4."""

    def chain(buf: bytearray) -> int:
        below = _ifd(buf, [(305, 2, 2, int.from_bytes(b"x\0", "little"))])
        for _ in range(4):
            below = _ifd(buf, [(50001, 13, 1, below)])
        return below

    return _with_pointer(directory, "deep.qptiff", 1, chain)


def pointers_to_10001_offsets(directory: Path) -> Path:
    """A QPTIFF of one fluorescence channel whose IFD's private tag of field type IFD has 10001 values,
    each the offset of an IFD of no entries: 10001 offsets tried, past `qptiff.max_tries`'s default,
    10000."""

    def offsets(buf: bytearray) -> int:
        buf += bytes(len(buf) % 2)
        empties = len(buf)
        buf += bytes(2 * 10001)
        at = len(buf)
        buf += struct.pack("<10001I", *(empties + 2 * k for k in range(10001)))
        return at

    return _with_pointer(directory, "tries.qptiff", 10001, offsets)


def chain_of_100001_ifds(directory: Path) -> Path:
    """A QPTIFF of one fluorescence channel followed in the main chain by 100000 IFDs of one Software
    entry each: 100001 IFDs, past `qptiff.max_ifds`'s default, 100000."""
    path = directory / "chain.qptiff"
    buf = _one_channel(path, np.arange(32 * 32, dtype=np.uint8).reshape(32, 32), tile=(16, 16))
    previous = struct.unpack_from("<I", buf, 4)[0]
    for _ in range(100000):
        at = _ifd(buf, [(305, 2, 2, int.from_bytes(b"x\0", "little"))])
        struct.pack_into("<I", buf, previous + 2 + 12 * struct.unpack_from("<H", buf, previous)[0], at)
        previous = at
    path.write_bytes(bytes(buf))
    return path


def lzw_padding_past_2_22_bytes(directory: Path) -> Path:
    """A QPTIFF of one fluorescence channel of 1101 rows of 4096 bytes in LZW strips of 1100 rows: its
    last strip, of 1 row, is padded with 4501504 zero bytes, past `qptiff.max_padding`'s default,
    2^22."""
    path = directory / "padded.qptiff"
    _one_channel(path, (np.arange(1101 * 4096) % 251).astype(np.uint8).reshape(1101, 4096), rowsperstrip=1100,
                 compression="lzw")
    return path


def lzw_tail_read_past_2_24_bytes(directory: Path) -> Path:
    """A QPTIFF of one fluorescence channel of zeros, 1900 rows of 8192 bytes in LZW strips of 1200
    rows, whose last strip, of 700 rows, ends the file followed by 2^24 zero bytes its byte count
    claims: its tail read up to more than 2^24 bytes, past `qptiff.max_tail_read`'s default."""
    path = directory / "long.qptiff"
    b = _one_channel(path, np.zeros((1900, 8192), np.uint8), rowsperstrip=1200, compression="lzw")
    with tifffile.TiffFile(path) as tf:
        counts = tf.pages.first.tags["StripByteCounts"]
        size = counts.valuebytecount // counts.count
        at_last = counts.valueoffset + (counts.count - 1) * size
        last_offset, last_count = tf.pages.first.dataoffsets[-1], tf.pages.first.databytecounts[-1]
    assert last_offset + last_count == len(b)
    b += bytes(1 << 24)
    b[at_last:at_last + size] = (last_count + (1 << 24)).to_bytes(size, "little")
    path.write_bytes(bytes(b))
    return path
