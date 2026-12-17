"""Inputs of the cases of formats/hdf4/tests/budgets.json that no fixture is: each public function writes
its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`past`); the private ones are their helpers. Each is a committed fixture with bytes appended and a
few patched, as formats/hdf4/generators/write_rejects.py patches its inputs, so that no HDF4 library
is needed."""

import struct
from pathlib import Path

import paths

# the defaults of the HDF4 profile's limits these inputs pass
# (rust/refkv-core/src/formats/hdf4/schema.json, `limits`)
MAX_BLOCKS = 1 << 16
MAX_DESCRIPTORS = 1 << 20
HEADER_BYTES = 1 << 20
ATTRIBUTE_BYTES = 1 << 24
MAX_LINKED_BLOCKS = 1 << 20
MAX_ROUNDS = 4096

NULL, LINKED, VERSION, VH, VS, SPECIAL = 1, 20, 30, 1962, 1963, 0x4000
SP_LINKED = 1
BLOCK_HINT = 1 << 16  # the bytes the parser reads ahead of a descriptor block (its BLOCK_HINT)
MOST_DESCRIPTORS = 0x7FFF  # the descriptors a block holds at most (its count is a signed 16-bit integer)


def _blocks(data: bytes) -> list[int]:
    """The offset of each descriptor block, in their chain."""
    out, at = [], 4
    while True:
        out.append(at)
        at = struct.unpack_from(">I", data, at + 2)[0]
        if at == 0:
            return out


def _descriptors(data: bytes) -> dict[tuple[int, int], int]:
    """Each descriptor's offset in the file, by its (tag, ref)."""
    out = {}
    for at in _blocks(data):
        for k in range(struct.unpack_from(">h", data, at)[0]):
            tag, ref = struct.unpack_from(">HH", data, at + 6 + 12 * k)
            out[(tag, ref)] = at + 6 + 12 * k
    return out


def _chained(data: bytearray, blocks: list[tuple[int, bytes]], order: list[int]) -> None:
    """`data` with descriptor `blocks` (each its count of descriptors and their bytes) appended, and
    chained after its last block in `order` (indexes of `blocks`)."""
    at = []
    for ndd, body in blocks:
        at.append(len(data))
        data += struct.pack(">hI", ndd, 0) + body
    previous = _blocks(bytes(data))[-1]
    for k in order:
        struct.pack_into(">I", data, previous + 2, at[k])
        previous = at[k]


def _appended(data: bytearray, elements: list[tuple[int, int, bytes]]) -> None:
    """`data` with `elements` (tag, ref, bytes) appended and described by a descriptor block chained
    after its last."""
    body = b""
    for tag, ref, b in elements:
        body += struct.pack(">HHII", tag, ref, len(data), len(b))
        data += b
    _chained(data, [(len(elements), body)], [0])


def _moved(data: bytearray, tag: int, ref: int, b: bytes) -> None:
    """`data` with the element (tag, ref) made `b`, appended, its descriptor pointed at it."""
    struct.pack_into(">II", data, _descriptors(bytes(data))[(tag, ref)] + 4, len(data), len(b))
    data += b


def _write(directory: Path, name: str, data: bytes | bytearray) -> Path:
    path = directory / name
    path.write_bytes(bytes(data))
    return path


def _fixture(name: str) -> bytearray:
    return bytearray(paths.fixture(f"hdf4/{name}").read_bytes())


def many_blocks(directory: Path) -> Path:
    """hdf4_methods.hdf with 65536 empty descriptor blocks chained after its own, one after another:
    more than `hdf4.max_blocks`'s default of 65536."""
    data = _fixture("hdf4_methods.hdf")
    _chained(data, [(0, b"")] * MAX_BLOCKS, list(range(MAX_BLOCKS)))
    return _write(directory, "many_blocks.hdf", data)


def many_descriptors(directory: Path) -> Path:
    """hdf4_methods.hdf with 33 blocks of 32767 null descriptors chained after its own: more
    descriptors than `hdf4.max_descriptors`'s default of 2^20."""
    data = _fixture("hdf4_methods.hdf")
    count = MAX_DESCRIPTORS // MOST_DESCRIPTORS + 1
    block = (MOST_DESCRIPTORS, struct.pack(">HHII", NULL, 0, 0, 0) * MOST_DESCRIPTORS)
    _chained(data, [block] * count, list(range(count)))
    return _write(directory, "many_descriptors.hdf", data)


def long_version(directory: Path) -> Path:
    """hdf4_methods.hdf with its version element (a header element) of 2^20 + 1 bytes, its text
    followed by NULs: more than `hdf4.header_bytes`'s default of 2^20."""
    data = _fixture("hdf4_methods.hdf")
    at, length = struct.unpack_from(">II", data, _descriptors(bytes(data))[(VERSION, 1)] + 4)
    version = bytes(data[at:at + length])
    _moved(data, VERSION, 1, version + bytes(HEADER_BYTES + 1 - len(version)))
    return _write(directory, "long_version.hdf", data)


def large_attribute(directory: Path) -> Path:
    """hdf4_groups.hdf with its first attribute of text (a Vdata of class Attr0.0 of one field of
    type 4) made of as many records as take more than `hdf4.attribute_bytes`'s default of 2^24 bytes,
    each spaces, its records' element appended."""
    data = _fixture("hdf4_groups.hdf")
    for (tag, ref), dd in sorted(_descriptors(bytes(data)).items()):
        at = struct.unpack_from(">I", data, dd + 4)[0]
        # a Vdata header of one field of type 4 (text): its count of fields, then the field's type
        if tag != VH or struct.unpack_from(">HH", data, at + 8) != (1, 4):
            continue
        p = at + 18
        p += 2 + struct.unpack_from(">H", data, p)[0]  # the field's name
        p += 2 + struct.unpack_from(">H", data, p)[0]  # the Vdata's name
        if bytes(data[p + 2:p + 2 + struct.unpack_from(">H", data, p)[0]]) != b"Attr0.0":
            continue
        size = struct.unpack_from(">H", data, at + 6)[0]
        records = ATTRIBUTE_BYTES // size + 1
        struct.pack_into(">I", data, at + 2, records)
        _moved(data, VS, ref, b" " * (size * records))
        return _write(directory, "large_attribute.hdf", data)
    raise ValueError("hdf4_groups.hdf has no attribute of text")


def _linked(name: str, directory: Path, length: int, per_table: int, tables: int) -> Path:
    """hdf4_tables.hdf with its linked element (a Vdata's records) made `length` bytes in blocks of 1
    byte, each of ref 0 (zeros), in a chain of `tables` link tables of `per_table` blocks, appended
    after 64 KiB of zeros (so that no read of the file's own bytes reads ahead into them), each before
    the one before it in the file."""
    data = _fixture("hdf4_tables.hdf")
    first = 1000
    header = next(dd for (tag, _), dd in _descriptors(bytes(data)).items() if tag & SPECIAL and tag != 0xFFFF
                  and struct.unpack_from(">H", data, struct.unpack_from(">I", data, dd + 4)[0])[0] == SP_LINKED)
    at = struct.unpack_from(">I", data, header + 4)[0]
    struct.pack_into(">HIIIH", data, at, SP_LINKED, length, 1, per_table, first)
    data += bytes(BLOCK_HINT)
    chain = [(LINKED, first + k, struct.pack(">H", first + k + 1 if k + 1 < tables else 0) + bytes(2 * per_table))
             for k in range(tables)]
    _appended(data, chain[::-1])
    return _write(directory, name, data)


def many_linked_blocks(directory: Path) -> Path:
    """hdf4_tables.hdf with its linked element (a Vdata's records) made 2^20 + 1 bytes in blocks of 1
    byte, each of ref 0 (zeros), in 17 link tables of 65535 blocks: more blocks than
    `hdf4.max_linked_blocks`'s default of 2^20."""
    per_table = 0xFFFF
    return _linked("many_linked_blocks.hdf", directory, MAX_LINKED_BLOCKS + 1, per_table,
                   MAX_LINKED_BLOCKS // per_table + 1)


def many_rounds(directory: Path) -> Path:
    """hdf4_tables.hdf with its linked element (a Vdata's records) made 4096 bytes in blocks of 1 byte,
    each of ref 0 (zeros), in a chain of 4096 link tables of 1 block, each read after the one before it
    names it: with the file's own reads, more than `hdf4.max_rounds`'s default of 4096 rounds of
    dependent reads."""
    return _linked("many_rounds.hdf", directory, MAX_ROUNDS, 1, MAX_ROUNDS)
