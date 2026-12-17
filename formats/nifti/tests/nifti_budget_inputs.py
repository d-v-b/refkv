"""Inputs of the cases of formats/nifti/tests/budgets.json that no fixture is: each public function
writes its files into the directory it is given and returns the path of the file to read
(python/tests/ir/test_format_budgets.py, the inputs past a limit's default, `past`); the private
ones are their helpers."""

import gzip
import struct
import zlib
from pathlib import Path

import paths

# the defaults of the NIfTI profile's limits these inputs pass
# (rust/refkv-core/src/formats/nifti/schema.json, `limits`)
MAX_HEADER = 1 << 24
GZIP_WINDOW = 1 << 24
GZIP_CHAIN = 1 << 20
# the bytes past `nifti.gzip_window`'s: each read of the raised window starts at the file's start,
# twice the last, so that a file far enough past it is read within `bytes_read`'s default, 2^24
# bytes and twice its size
PAST = 1 << 16

# the bytes of a NIfTI-1 header, and its extender's after it
HEADER = 348
EXTENDER = 4
# an empty stored deflate block, not the last, from a byte boundary: it inflates to no bytes
# (RFC 1951 §3.2.4)
EMPTY_BLOCK = b"\x00\x00\x00\xff\xff"


def _gzip(data: bytes, at: int = 0, gap: int = 0) -> bytes:
    """A gzip member of `data`, its deflate data running on through `gap` bytes of empty stored blocks
    after the bytes that inflate to its first `at`, when `gap` is not 0."""
    deflate = zlib.compressobj(9, zlib.DEFLATED, -15)
    stream = deflate.compress(data[:at]) + deflate.flush(zlib.Z_SYNC_FLUSH)
    stream += EMPTY_BLOCK * (gap // len(EMPTY_BLOCK)) + deflate.compress(data[at:]) + deflate.flush()
    return b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\xff" + stream + struct.pack("<II", zlib.crc32(data), len(data))


def long_gzip_window(directory: Path) -> Path:
    """nifti_gzip_n1_be_ext's stream, its deflate data running on through empty stored blocks after
    its NIfTI header's 348 bytes, 64 KiB more than `nifti.gzip_window`'s default of 2^24 bytes of
    them: the bytes after the header start past them."""
    data = gzip.decompress(paths.fixture("nifti/nifti_gzip_n1_be_ext.nii.gz").read_bytes())
    path = directory / "f.nii.gz"
    path.write_bytes(_gzip(data, HEADER, GZIP_WINDOW + PAST))
    return path


def long_gzip_chain(directory: Path) -> Path:
    """nifti_gzip_n1_be_ext (big-endian), its one extension's comment followed by zeros to more than
    `nifti.gzip_chain`'s default of 2^20 bytes, and its voxel data after it."""
    data = gzip.decompress(paths.fixture("nifti/nifti_gzip_n1_be_ext.nii.gz").read_bytes())
    vox = int(struct.unpack(">f", data[108:112])[0])
    start = HEADER + EXTENDER
    esize, ecode = struct.unpack(">ii", data[start : start + 8])
    size = GZIP_CHAIN + 16
    extension = struct.pack(">ii", size, ecode) + data[start + 8 : start + esize] + bytes(size - esize)
    header = bytearray(data[:start])
    header[108:112] = struct.pack(">f", start + size)
    path = directory / "f.nii.gz"
    path.write_bytes(_gzip(bytes(header) + extension + data[vox:]))
    return path


def long_pair_header(directory: Path) -> Path:
    """nifti_pair_n1_le_int16's header and image, its header file with one comment extension (code 6)
    of zeros, more than `nifti.max_header`'s default of 2^24 bytes."""
    hdr = bytearray(paths.fixture("nifti/nifti_pair_n1_le_int16.hdr").read_bytes()[:HEADER])
    size = MAX_HEADER + 16
    path = directory / "f.hdr"
    path.write_bytes(bytes(hdr) + b"\x01\x00\x00\x00" + struct.pack("<ii", size, 6) + bytes(size - 8))
    (directory / "f.img").write_bytes(paths.fixture("nifti/nifti_pair_n1_le_int16.img").read_bytes())
    return path
