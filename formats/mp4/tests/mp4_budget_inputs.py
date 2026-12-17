"""Inputs of the cases of formats/mp4/tests/budgets.json that no fixture is: each public function writes
its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`make`); the private ones are their helpers."""

import struct
from pathlib import Path

import av
import numpy as np
import paths

# the boxes that hold the boxes of a track's sample table
CONTAINERS = {b"moov", b"trak", b"mdia", b"minf", b"stbl"}


def _boxes(data: bytes | bytearray, start: int = 0, end: int | None = None):
    """Each box of `data` from `start` to `end`, and those of the containers among them, depth first: its
    offset, type and header size."""
    end = len(data) if end is None else end
    while start < end:
        size, typ = struct.unpack_from(">I4s", data, start)
        header = 8
        if size == 1:
            size, header = struct.unpack_from(">Q", data, start + 8)[0], 16
        elif size == 0:
            size = end - start
        yield start, typ, header
        if typ in CONTAINERS:
            yield from _boxes(data, start + header, start + size)
        start += size


def mjpeg_frame_header_past_2_20_bytes(directory: Path) -> Path:
    """mov_mjpeg_late_header.mov, its one track's samples one chunk at the start of its mdat, with comment
    segments of 1114129 bytes after its first sample's SOI: the sample's JPEG frame header more than 2^20
    bytes in, past `mp4.jpeg_head`'s default. The mdat, the first sample's size and the chunk offsets
    after it are made to follow."""
    data = bytearray(paths.fixture("mp4/mov_mjpeg_late_header.mov").read_bytes())
    found = {typ: (at, header) for at, typ, header in _boxes(data)}
    stco, header = found[b"stco"]
    (chunks,) = struct.unpack_from(">I", data, stco + header + 4)
    first = struct.unpack_from(">I", data, stco + header + 8)[0]
    assert data[first:first + 2] == b"\xff\xd8"
    comments = (b"\xff\xfe" + struct.pack(">H", 65535) + bytes(65533)) * 17
    for k in range(chunks):  # the chunks after the first sample's SOI
        at = stco + header + 8 + 4 * k
        (offset,) = struct.unpack_from(">I", data, at)
        if offset > first:
            struct.pack_into(">I", data, at, offset + len(comments))
    stsz, header = found[b"stsz"]
    assert struct.unpack_from(">I", data, stsz + header + 4)[0] == 0  # sizes of their own
    first_size = stsz + header + 12
    struct.pack_into(">I", data, first_size, struct.unpack_from(">I", data, first_size)[0] + len(comments))
    mdat, header = found[b"mdat"]
    assert header == 8
    assert mdat < first < stsz
    struct.pack_into(">I", data, mdat, struct.unpack_from(">I", data, mdat)[0] + len(comments))
    data[first + 2:first + 2] = comments
    path = directory / "late.mov"
    path.write_bytes(bytes(data))
    return path


def h264_group_of_1025_samples(directory: Path) -> Path:
    """An MP4 of 1025 pictures of 16 × 16 pixels, H.264 by libx264 (through PyAV) with no keyframe but the
    first: a group of pictures of 1025 samples, past `mp4.max_group`'s default, 1024."""
    path = directory / "group.mp4"
    with av.open(str(path), "w", format="mp4") as container:
        stream = container.add_stream("libx264", rate=25, options={
            "bf": "0", "x264-params": "scenecut=0:keyint=2000:min-keyint=2000"})
        stream.width, stream.height, stream.pix_fmt = 16, 16, "yuv420p"
        for k in range(1025):
            frame = av.VideoFrame.from_ndarray(np.full((16, 16, 3), k % 256, np.uint8), format="rgb24")
            container.mux(stream.encode(frame))
        container.mux(stream.encode())
    return path
