"""Inputs of the cases of formats/nd2/tests/budgets.json that no fixture is: each public function writes
its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`past`); the private ones are their helpers."""

import struct
import zlib
from pathlib import Path

import paths

# the default of `nd2.inflate` (rust/refkv-core/src/formats/nd2/schema.json, `limits`)
INFLATE = 1 << 26

HEAD = 112  # the file's header chunk: its magic, lengths, signature and version
MAGIC = 0x0ABECEDA
MAP = b"ND2 CHUNK MAP SIGNATURE 0000001!"


def _name(name: str) -> bytes:
    """An LV record's name: its length in UTF-16 units, NUL included, and its UTF-16 text."""
    return bytes([len(name) + 1]) + (name + "\0").encode("utf-16le")


def _file(head: bytes, chunks: list[tuple[bytes, bytes]]) -> bytes:
    """An ND2 file of `head` (its header chunk) and `chunks` (name, data), and its chunk map."""
    out, entries = bytearray(head), []
    for name, data in chunks:
        entries.append(name + struct.pack("<QQ", len(out), len(data)))
        padded = name.ljust(4072, b"\0")
        out += struct.pack("<IIQ", MAGIC, len(padded), len(data)) + padded + data
    body = b"".join(entries) + MAP + bytes(16)
    at = len(out)
    name = b"ND2 FILEMAP SIGNATURE NAME 0001!"
    out += struct.pack("<IIQ", MAGIC, len(name), len(body)) + name + body + MAP + struct.pack("<Q", at)
    return bytes(out)


def long_text_attributes(directory: Path) -> Path:
    """nd2_reject_inflate_limit.nd2 with its compressed ImageAttributesLV! chunk's padding a text of
    2^25 + 1 UTF-16 units in place of bytes: one LV record, inflating to more than `nd2.inflate`'s
    default of 2^26 bytes (within `nd2.profile_records`, which counts a byte array's bytes but a
    text as one record)."""
    data = paths.fixture("nd2/nd2_reject_inflate_limit.nd2").read_bytes()
    _, name_length, data_length = struct.unpack_from("<IIQ", data, HEAD)
    at = HEAD + 16 + name_length
    prefix, structure = data[at:at + 12], zlib.decompress(data[at + 12:at + data_length])
    attributes = structure[:structure.index(bytes([9]) + _name("pad"))]
    text = bytes([8]) + _name("pad") + ("x" * (INFLATE // 2 + 1) + "\0").encode("utf-16le")
    path = directory / "long_text_attributes.nd2"
    path.write_bytes(_file(data[:HEAD], [(b"ImageAttributesLV!", prefix + zlib.compress(attributes + text))]))
    return path
