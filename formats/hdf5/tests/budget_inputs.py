"""Inputs of the cases of formats/hdf5/tests/budgets.json that no fixture is: each public function writes
its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`limits`, `layouts` and their inputs past a limit's default, `past`); the private ones are their
helpers."""

import zlib
from pathlib import Path

import h5py
import numpy as np

# the defaults of the HDF5 profile's limits these inputs pass
# (rust/refkv-core/src/formats/hdf5/schema.json, `limits`)
DATATYPE_DEPTH = 16
HEADER_BLOCKS = 1000
MAX_OBJECTS = 131072
MAX_STRINGS = 1 << 20
STORAGE_BYTES = 1 << 26
LAYOUT_DEPTH = 64
LAYOUT_WORK = 8
LAYOUT_FLOOR = 1 << 23  # the units of work `hdf5.layout_work` counts times of, at least


def _chain(directory: Path, name: str, groups: int) -> Path:
    """An HDF5 file of the groups g0 to g<groups - 1> at its root, each but the last with a soft link
    `next` to the one after: its own nodes 1 group deep, its links presenting the last `groups`
    groups deep."""
    path = directory / name
    with h5py.File(path, "w") as f:
        for i in range(groups):
            group = f.create_group(f"g{i}")
            if i < groups - 1:
                group["next"] = h5py.SoftLink(f"/g{i + 1}")
    return path


def soft_link_chain(directory: Path) -> Path:
    """An HDF5 file of the groups g0, g1 and g2, each but the last with a soft link `next` to the one
    after: its own nodes 1 group deep, its links presenting g2 3 groups deep."""
    return _chain(directory, "chain.h5", 3)


def long_soft_link_chain(directory: Path) -> Path:
    """The chain of `soft_link_chain` of 66 groups: its links present the last group 66 groups deep,
    past `hdf5.layout_depth`'s default of 64."""
    return _chain(directory, "long_chain.h5", LAYOUT_DEPTH + 2)


def linked_copies(directory: Path) -> Path:
    """An HDF5 file of a group `big` of 140 groups, each of an attribute of 60000 bytes of text (more
    than 2^23 bytes in all), and 9 soft links to `big` at the root: the VirtualiZarr layout presents
    `big` 10 times, more than `hdf5.layout_work`'s default of 8 times the work of presenting the
    file's own nodes."""
    path = directory / "linked_copies.h5"
    text = np.bytes_(b"x" * 60000)
    with h5py.File(path, "w", libver="latest") as f:
        big = f.create_group("big")
        for i in range(-(-LAYOUT_FLOOR // len(text))):
            big.create_group(f"g{i}").attrs["text"] = text
        for i in range(LAYOUT_WORK + 1):
            f[f"link{i}"] = h5py.SoftLink("/big")
    return path


def nested_compound(directory: Path) -> Path:
    """An HDF5 file of one dataset whose compound datatype nests 17 compounds, one inside the other:
    deeper than `hdf5.max_datatype_depth`'s default of 16."""
    dtype = np.dtype([("x", "<i4")])
    for _ in range(DATATYPE_DEPTH):
        dtype = np.dtype([("x", dtype)])
    path = directory / "nested_compound.h5"
    with h5py.File(path, "w") as f:
        f.create_dataset("nested", shape=(2,), dtype=dtype)
    return path


def _attributes_in_turn(groups: list[h5py.Group], count: int, value: np.ndarray | np.generic) -> None:
    """`count` attributes `value` on each of `groups`, each group's in turn: each object header in the
    earliest format, full, takes a block of its own for each, as another group's block follows its
    last."""
    for i in range(count):
        for group in groups:
            group.attrs[f"a{i}"] = value


def many_header_blocks(directory: Path) -> Path:
    """An HDF5 file (the earliest format) of two groups, each of 1001 attributes written in turn:
    each group's object header of more than 1000 blocks, `hdf5.max_header_blocks`'s default."""
    path = directory / "many_header_blocks.h5"
    with h5py.File(path, "w", libver="earliest") as f:
        _attributes_in_turn([f.create_group("a"), f.create_group("b")], HEADER_BLOCKS + 1, np.int64(0))
    return path


def many_rounds(directory: Path) -> Path:
    """An HDF5 file (the earliest format) of 5 groups nested one in another, each of 900 attributes of
    1 KiB written in turn: each object header of 900 blocks, whose blocks the walk reads one after
    another, one group's header after its parent's, more than `hdf5.max_rounds`'s default of 4096
    rounds of dependent reads in all."""
    path = directory / "many_rounds.h5"
    with h5py.File(path, "w", libver="earliest") as f:
        groups = []
        parent: h5py.Group = f
        for i in range(5):
            parent = parent.create_group(f"g{i}")
            groups.append(parent)
        _attributes_in_turn(groups, 900, np.zeros(128))
    return path


def many_objects(directory: Path) -> Path:
    """An HDF5 file of 131072 named datatypes at its root (objects the walk reaches, which present no
    node): with the root, more objects than `hdf5.max_objects`'s default of 131072."""
    path = directory / "many_objects.h5"
    with h5py.File(path, "w", libver="latest") as f:
        for i in range(MAX_OBJECTS):
            f[f"{i}"] = np.dtype("i1")
    return path


def many_strings(directory: Path) -> Path:
    """An HDF5 file of a dataset of 2^20 + 1 variable-length strings, chunked and deflated, each the
    same string of the one global heap object: more strings than `hdf5.max_strings`'s default of
    2^20 (its elements, 16 bytes each, within `hdf5.max_storage_bytes`'s default)."""
    path = directory / "many_strings.h5"
    count, chunk = MAX_STRINGS + 1, 1 << 16
    with h5py.File(path, "w") as f:
        strings = f.create_dataset("strings", shape=(count,), chunks=(chunk,), dtype=h5py.string_dtype(),
                                   compression="gzip")
        strings[0] = "s"
        _, raw = strings.id.read_direct_chunk((0,))
        element = zlib.decompress(raw)[:16]
        whole = zlib.compress(element * chunk)
        for start in range(0, count, chunk):
            strings.id.write_direct_chunk((start,), whole)
    return path


def large_records(directory: Path) -> Path:
    """An HDF5 file of a dataset of 2^14 + 1 compound records of a text of 4096 bytes (records, which
    the reader reads to describe them), chunked and deflated, each chunk of zeros: 2^26 + 4096 bytes,
    more than `hdf5.max_storage_bytes`'s default of 2^26."""
    path = directory / "large_records.h5"
    record, chunk = np.dtype([("text", "S4096")]), 256
    with h5py.File(path, "w") as f:
        records = f.create_dataset("records", shape=(STORAGE_BYTES // record.itemsize + 1,), chunks=(chunk,),
                                   dtype=record, compression="gzip")
        zeros = zlib.compress(bytes(chunk * record.itemsize))
        for start in range(0, records.shape[0], chunk):
            records.id.write_direct_chunk((start,), zeros)
    return path
