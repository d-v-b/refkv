"""Inputs of the NDPI budget tests (formats/ndpi/tests/test_ndpi.py and
python/tests/ir/test_format_budgets.py) that no fixture is: each public function writes its file into
the directory it is given and returns its path; the private ones are their helpers."""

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


def _strip_of(fixture: str) -> bytes:
    """IFD 0's one strip of `fixture`."""
    data = paths.fixture(f"ndpi/{fixture}").read_bytes()
    first = struct.unpack_from("<I", data, 4)[0]
    count = struct.unpack_from("<H", data, first)[0]
    fields = {}
    for k in range(count):
        tag, _, _, value = struct.unpack_from("<HHII", data, first + 2 + 12 * k)
        fields[tag] = value
    return data[fields[273]:fields[273] + fields[279]]


def _long_frame_header(directory: Path, before: int) -> Path:
    """edge_ndpi_frames.ndpi with its first level's strip, of no McuStarts, given comment segments of
    `before` bytes or more between its SOI and the rest of its stream: its frame header that many
    bytes further in."""
    strip = _strip_of("edge_ndpi_frames.ndpi")
    assert strip[:2] == b"\xff\xd8"
    comments = b""
    while len(comments) < before:
        comments += b"\xff\xfe" + struct.pack(">H", 65535) + bytes(65533)
    return _restripped(directory, "long_frame_header.ndpi", "edge_ndpi_frames.ndpi", strip[:2] + comments + strip[2:])


def _long_stream_header(directory: Path, before: int) -> Path:
    """ndpi_jpegxr_cy5.ndpi with its level's JPEG XR stream's image directory moved `before` bytes or
    more into the stream, after zero bytes, its entries as they are (their offsets name the same
    bytes)."""
    stream = _strip_of("ndpi_jpegxr_cy5.ndpi")
    assert stream[:4] == b"II\xbc\x01"
    old = struct.unpack_from("<I", stream, 4)[0]
    n = struct.unpack_from("<H", stream, old)[0]
    directory_bytes = stream[old:old + 2 + 12 * n] + bytes(4)
    at = len(stream) + before + (len(stream) + before) % 2
    moved = bytearray(stream + bytes(at - len(stream)) + directory_bytes)
    struct.pack_into("<I", moved, 4, at)
    return _restripped(directory, "long_stream_header.ndpi", "ndpi_jpegxr_cy5.ndpi", bytes(moved))


def _long_fluorescence(directory: Path, length: int) -> Path:
    """ndpi_jpegxr_cy5.ndpi with its Fluorescence (tag 65434) the text `length` bytes long, then a NUL,
    appended to the file."""
    data = bytearray(paths.fixture("ndpi/ndpi_jpegxr_cy5.ndpi").read_bytes())
    text = bytes(65 + k % 26 for k in range(length))
    at = len(data) + len(data) % 2
    data += bytes(at - len(data)) + text + b"\0"
    first = struct.unpack_from("<I", data, 4)[0]
    for k in range(struct.unpack_from("<H", data, first)[0]):
        entry = first + 2 + 12 * k
        if struct.unpack_from("<H", data, entry)[0] == 65434:
            struct.pack_into("<HII", data, entry + 2, 2, length + 1, at)
    path = directory / "long_fluorescence.ndpi"
    path.write_bytes(bytes(data))
    return path


def frame_header_past_the_default(directory: Path) -> Path:
    """A strip whose frame header is 2^20 bytes or more in, past `ndpi.max_frame_read`'s default."""
    return _long_frame_header(directory, 1 << 20)


def stream_header_past_the_default(directory: Path) -> Path:
    """A JPEG XR stream whose header is 2^16 bytes or more in, past `ndpi.max_stream_read`'s default."""
    return _long_stream_header(directory, 1 << 16)


def fluorescence_of_3000_bytes(directory: Path) -> Path:
    """Level 0's Fluorescence 3000 bytes long, longer than 1024 bytes."""
    return _long_fluorescence(directory, 3000)


# a Magnification of -1 as a FLOAT held in its entry: the IFD's is not an image's
NOT_AN_IMAGE = struct.unpack("<I", struct.pack("<f", -1.0))[0]


def _ifds(data: bytes | bytearray) -> list[int]:
    """The offsets of the main chain's IFDs of the NDPI `data`, each within its first 4 GB."""
    out, at = [], struct.unpack_from("<I", data, 4)[0]
    while at:
        out.append(at)
        at = struct.unpack_from("<I", data, at + 2 + 12 * struct.unpack_from("<H", data, at)[0])[0]
    return out


def _ifd(data: bytearray, entries: list[tuple[int, int, int, int]]) -> int:
    """An NDPI IFD of `entries` (tag, type, count, value held in the entry), appended to `data` at an
    even offset, with no IFD after it (its next offset of 8 bytes 0) and its entries' high words 0: its
    offset."""
    data += bytes(len(data) % 2)
    at = len(data)
    data += struct.pack("<H", len(entries)) + b"".join(struct.pack("<HHII", *e) for e in entries)
    data += bytes(8 + 4 * len(entries))
    return at


def _repointed(directory: Path, name: str, count: int, value) -> Path:
    """ndpi_pointers.ndpi with its macro image's private tag of field type IFD (65449) made `count`
    values at the offset `value(data)` gives once it has appended what they lead to."""
    data = bytearray(paths.fixture("ndpi/ndpi_pointers.ndpi").read_bytes())
    entries = [at + 2 + 12 * k for at in _ifds(data) for k in range(struct.unpack_from("<H", data, at)[0])]
    entry = next(e for e in entries if struct.unpack_from("<H", data, e)[0] == 65449)
    struct.pack_into("<HII", data, entry + 2, 13, count, value(data))
    path = directory / name
    path.write_bytes(bytes(data))
    return path


def pointers_5_deep(directory: Path) -> Path:
    """The macro image's private tag of field type IFD leads to an IFD whose own leads to another, and
    so on, 5 levels below the main chain: past `ndpi.max_depth`'s default, 4."""

    def chain(data: bytearray) -> int:
        below = _ifd(data, [(254, 4, 1, 0)])
        for _ in range(4):
            below = _ifd(data, [(65449, 13, 1, below)])
        return below

    return _repointed(directory, "deep.ndpi", 1, chain)


def pointers_to_10001_offsets(directory: Path) -> Path:
    """The macro image's private tag of field type IFD has 10001 values, each the offset of an IFD of
    no entries: 10001 offsets tried, past `ndpi.max_tries`'s default, 10000."""

    def offsets(data: bytearray) -> int:
        data += bytes(len(data) % 2)
        empties = len(data)
        data += bytes(2 * 10001)
        at = len(data)
        data += struct.pack("<10001I", *(empties + 2 * k for k in range(10001)))
        return at

    return _repointed(directory, "tries.ndpi", 10001, offsets)


def chain_of_100001_ifds(directory: Path) -> Path:
    """ndpi_pointers.ndpi with 100000 IFDs after its main chain's last, each of one entry, a Magnification
    of -1, not an image: more than 100000 IFDs, past `ndpi.max_ifds`'s default."""
    data = bytearray(paths.fixture("ndpi/ndpi_pointers.ndpi").read_bytes())
    previous = _ifds(data)[-1]
    for _ in range(100000):
        at = _ifd(data, [(65421, 11, 1, NOT_AN_IMAGE)])
        struct.pack_into("<I", data, previous + 2 + 12 * struct.unpack_from("<H", data, previous)[0], at)
        previous = at
    path = directory / "chain.ndpi"
    path.write_bytes(bytes(data))
    return path
