"""Inputs of the NDPI budget tests (formats/ndpi/tests/test_ndpi.py) that no fixture is: each function
writes its file into the directory it is given and returns its path."""

import struct
from pathlib import Path

import paths


def _restripped(directory: Path, name: str, fixture: str, strip: bytes) -> Path:
    """`fixture` with IFD 0's one strip replaced by `strip`, appended to the file: its StripOffsets and
    StripByteCounts, each one LONG held in its entry, made to name it."""
    data = bytearray(paths.fixture(f"ndpi/{fixture}").read_bytes())
    first = struct.unpack_from("<I", data, 4)[0]
    count = struct.unpack_from("<H", data, first)[0]
    at = len(data) + len(data) % 2
    data += bytes(at - len(data)) + strip
    for k in range(count):
        entry = first + 2 + 12 * k
        tag, typ, n = struct.unpack_from("<HHI", data, entry)
        if tag in (273, 279):
            assert (typ, n) == (4, 1)
            struct.pack_into("<I", data, entry + 8, at if tag == 273 else len(strip))
    path = directory / name
    path.write_bytes(bytes(data))
    return path


def strip_of(fixture: str) -> bytes:
    """IFD 0's one strip of `fixture`."""
    data = paths.fixture(f"ndpi/{fixture}").read_bytes()
    first = struct.unpack_from("<I", data, 4)[0]
    count = struct.unpack_from("<H", data, first)[0]
    fields = {}
    for k in range(count):
        tag, _, _, value = struct.unpack_from("<HHII", data, first + 2 + 12 * k)
        fields[tag] = value
    return data[fields[273]:fields[273] + fields[279]]


def long_frame_header(directory: Path, before: int) -> Path:
    """edge_ndpi_frames.ndpi with its first level's strip, of no McuStarts, given comment segments of
    `before` bytes or more between its SOI and the rest of its stream: its frame header that many
    bytes further in."""
    strip = strip_of("edge_ndpi_frames.ndpi")
    assert strip[:2] == b"\xff\xd8"
    comments = b""
    while len(comments) < before:
        comments += b"\xff\xfe" + struct.pack(">H", 65535) + bytes(65533)
    return _restripped(directory, "long_frame_header.ndpi", "edge_ndpi_frames.ndpi", strip[:2] + comments + strip[2:])


def long_stream_header(directory: Path, before: int) -> Path:
    """ndpi_jpegxr_cy5.ndpi with its level's JPEG XR stream's image directory moved `before` bytes or
    more into the stream, after zero bytes, its entries as they are (their offsets name the same
    bytes)."""
    stream = strip_of("ndpi_jpegxr_cy5.ndpi")
    assert stream[:4] == b"II\xbc\x01"
    old = struct.unpack_from("<I", stream, 4)[0]
    n = struct.unpack_from("<H", stream, old)[0]
    directory_bytes = stream[old:old + 2 + 12 * n] + bytes(4)
    at = len(stream) + before + (len(stream) + before) % 2
    moved = bytearray(stream + bytes(at - len(stream)) + directory_bytes)
    struct.pack_into("<I", moved, 4, at)
    return _restripped(directory, "long_stream_header.ndpi", "ndpi_jpegxr_cy5.ndpi", bytes(moved))
