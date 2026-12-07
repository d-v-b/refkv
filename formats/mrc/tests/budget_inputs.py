"""Inputs of the cases of formats/mrc/tests/budgets.json that no fixture is: each public function
writes its file into the directory it is given and returns its path
(python/tests/ir/test_format_budgets.py, the inputs past a limit's default, `past`)."""

import gzip
import struct
import zlib
from pathlib import Path

import paths

# the default of the MRC profile's limit `mrc.gzip_window`
# (rust/refkv-core/src/formats/mrc/schema.json, `limits`)
GZIP_WINDOW = 1 << 24
# the bytes past it: each read of the raised window starts at the file's start, twice the last, so
# that a file far enough past it is read within `bytes_read`'s default, 2^24 bytes and twice its size
PAST = 1 << 16

# the first bytes of a stream that choosing a gzipped file's profile inflates (spec/zarrify.md §1.2
# <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>), fewer than the MRC
# header's 1024
SNIFF = 552
# an empty stored deflate block, not the last, from a byte boundary: it inflates to no bytes
# (RFC 1951 §3.2.4)
EMPTY_BLOCK = b"\x00\x00\x00\xff\xff"


def long_gzip_window(directory: Path) -> Path:
    """mrc_gzip_be_extended's stream, its deflate data running on through empty stored blocks after
    its first 552 bytes, 64 KiB more than `mrc.gzip_window`'s default of 2^24 bytes of them: the rest of
    its 1024-byte header starts past them."""
    data = gzip.decompress(paths.fixture("mrc/mrc_gzip_be_extended.mrc.gz").read_bytes())
    deflate = zlib.compressobj(9, zlib.DEFLATED, -15)
    stream = deflate.compress(data[:SNIFF]) + deflate.flush(zlib.Z_SYNC_FLUSH)
    stream += EMPTY_BLOCK * ((GZIP_WINDOW + PAST) // len(EMPTY_BLOCK))
    stream += deflate.compress(data[SNIFF:]) + deflate.flush()
    trailer = struct.pack("<II", zlib.crc32(data), len(data))
    path = directory / "f.mrc.gz"
    path.write_bytes(b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\xff" + stream + trailer)
    return path
