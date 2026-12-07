"""Inputs of the cases of formats/tiff/tests/budgets.json that no fixture is: each public function
writes its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`make`); the private ones are their helpers."""

import struct
import sys
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from types import ModuleType

import numpy as np
import paths
import tifffile


def _entry(tag: int, typ: int, count: int, value: int) -> bytes:
    return struct.pack("<HHII", tag, typ, count, value)


def _ifd(buf: bytearray, entries: list[bytes]) -> int:
    """An IFD of `entries` (sorted by tag), appended to the classic little-endian TIFF `buf` at an even
    offset, with no IFD after it: its offset."""
    buf += bytes(len(buf) % 2)
    at = len(buf)
    buf += struct.pack("<H", len(entries)) + b"".join(sorted(entries)) + bytes(4)
    return at


def _image(buf: bytearray, side: int, subifds: int | None) -> int:
    """An uncompressed `side` × `side` uint8 image of one strip, with a SubIFD at `subifds`, appended to
    `buf`: its IFD's offset."""
    buf += bytes(len(buf) % 2)
    strip = len(buf)
    buf += bytes(range(side * side))
    entries = [_entry(256, 3, 1, side), _entry(257, 3, 1, side), _entry(258, 3, 1, 8), _entry(259, 3, 1, 1),
               _entry(262, 3, 1, 1), _entry(273, 4, 1, strip), _entry(277, 3, 1, 1), _entry(278, 3, 1, side),
               _entry(279, 4, 1, side * side)]
    if subifds is not None:
        entries.append(_entry(330, 4, 1, subifds))
    return _ifd(buf, entries)


def subifds_5_deep(directory: Path) -> Path:
    """A TIFF of one 16 × 16 image whose SubIFD has a SubIFD, and so on, 5 levels below the main chain,
    each an image of one strip: past `tiff.max_depth`'s default, 4."""
    buf = bytearray(b"II*\0\0\0\0\0")
    below = None
    for side in (2, 4, 6, 8, 12):  # the deepest first
        below = _image(buf, side, below)
    struct.pack_into("<I", buf, 4, _image(buf, 16, below))
    path = directory / "deep.tif"
    path.write_bytes(bytes(buf))
    return path


def chain_of_100001_ifds(directory: Path) -> Path:
    """A TIFF of one 8 × 8 image followed in the main chain by 100000 IFDs of one Software entry each:
    100001 IFDs, past `tiff.max_ifds`'s default, 100000."""
    buf = bytearray(b"II*\0\0\0\0\0")
    first = _image(buf, 8, None)
    struct.pack_into("<I", buf, 4, first)
    previous = first
    for _ in range(100000):
        at = _ifd(buf, [_entry(305, 2, 2, int.from_bytes(b"x\0", "little"))])
        struct.pack_into("<I", buf, previous + 2 + 12 * struct.unpack_from("<H", buf, previous)[0], at)
        previous = at
    path = directory / "chain.tif"
    path.write_bytes(bytes(buf))
    return path


def imagej_of_100001_slices(directory: Path) -> Path:
    """An ImageJ stack of 100001 slices of 2 × 2 pixels in one IFD, its slices after the first following
    IFD 0's strip: 100001 planes, past `tiff.max_planes`'s default, 100000."""
    path = directory / "slices.tif"
    data = (np.arange(100001 * 4) % 251).astype(np.uint8).reshape(100001, 2, 2)
    tifffile.imwrite(path, data, imagej=True, truncate=True, metadata={"axes": "ZYX"})
    return path


def _set_writer() -> ModuleType:
    """formats/tiff/generators/write_set_fixtures.py, the writer of the Micro-Manager fixtures."""
    spec = spec_from_file_location("tiff_write_set_fixtures", paths.of("tiff").generators / "write_set_fixtures.py")
    assert spec is not None
    assert spec.loader is not None
    module = module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def micromanager_summary_past_2_24_bytes(directory: Path) -> Path:
    """A Micro-Manager stack of one plane, as the fixtures' writer writes mm_single_MMStack_Pos0.ome.tif,
    whose summary holds a comment of 2^24 bytes: a summary past `tiff.max_summary`'s default, 2^24
    bytes."""
    w = _set_writer()
    vars(w)["OUT"] = directory  # the directory it writes into
    summary = {"Channels": 1, "Slices": 1, "Frames": 1, "UUID": "390dd25c-dc45-45a8-b421-44772f3de4f4",
               "Comment": "x" * (1 << 24)}
    w.write("long_MMStack_Pos0.ome.tif", [w.plane(0)], summary=summary, index=[(0, 0, 0, 0)])
    return directory / "long_MMStack_Pos0.ome.tif"


def lzw_padding_past_2_22_bytes(directory: Path) -> Path:
    """An image of 1101 rows of 4096 bytes in LZW strips of 1100 rows: its last strip, of 1 row, is
    padded with 4501504 zero bytes, past `tiff.max_padding`'s default, 2^22."""
    path = directory / "padded.tif"
    data = (np.arange(1101 * 4096) % 251).astype(np.uint8).reshape(1101, 4096)
    tifffile.imwrite(path, data, rowsperstrip=1100, compression="lzw", metadata=None)
    return path


def lzw_tail_read_past_2_24_bytes(directory: Path) -> Path:
    """An image of zeros, 1900 rows of 8192 bytes in LZW strips of 1200 rows, whose last strip, of 700
    rows, ends the file followed by 2^24 zero bytes its byte count claims: its tail read up to more than
    2^24 bytes, past `tiff.max_tail_read`'s default."""
    path = directory / "long.tif"
    tifffile.imwrite(path, np.zeros((1900, 8192), np.uint8), rowsperstrip=1200, compression="lzw", metadata=None)
    with tifffile.TiffFile(path) as tf:
        counts = tf.pages.first.tags["StripByteCounts"]
        size = counts.valuebytecount // counts.count
        at_last = counts.valueoffset + (counts.count - 1) * size
        last_offset, last_count = tf.pages.first.dataoffsets[-1], tf.pages.first.databytecounts[-1]
    b = bytearray(path.read_bytes())
    assert last_offset + last_count == len(b)
    b += bytes(1 << 24)
    b[at_last:at_last + size] = (last_count + (1 << 24)).to_bytes(size, "little")
    path.write_bytes(bytes(b))
    return path
