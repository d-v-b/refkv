"""Inputs of the cases of formats/ims/tests/budgets.json that no fixture is: each public function writes
its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`past`); the private ones are their helpers."""

from pathlib import Path

import h5py
import numpy as np

# the defaults of the IMS profile's limits these inputs pass
# (rust/refkv-core/src/formats/ims/schema.json, `limits`)
MAX_LEVELS = 64
MAX_CHANNELS = 1024
MAX_COLOR_TABLES = 1 << 24
MAX_OBJECTS = 100000
WALK_DEPTH = 64


def _text(value: str) -> np.ndarray:
    """An attribute as Imaris writes it: an array of 1-character strings."""
    return np.frombuffer(value.encode(), dtype="S1")


def _imaris(f: h5py.File, levels: int = 1, channels: int = 1) -> None:
    """The Imaris layout of `levels` resolution levels of one time point of `channels` channels, each
    an image of 1 × 4 × 4 uint8 in one chunk."""
    f.attrs["ImarisDataSet"] = _text("ImarisDataSet")
    f.attrs["ImarisVersion"] = _text("5.5.0")
    f.attrs["DataSetDirectoryName"] = _text("DataSet")
    f.attrs["DataSetInfoDirectoryName"] = _text("DataSetInfo")
    f.attrs["NumberOfDataSets"] = np.array([1], dtype="u4")
    for r in range(levels):
        for c in range(channels):
            g = f.create_group(f"DataSet/ResolutionLevel {r}/TimePoint 0/Channel {c}")
            for axis, n in (("X", 4), ("Y", 4), ("Z", 1)):
                g.attrs[f"ImageSize{axis}"] = _text(str(n))
            g.create_dataset("Data", data=np.zeros((1, 4, 4), dtype="u1"), chunks=(1, 4, 4))


def many_levels(directory: Path) -> Path:
    """An Imaris file of 65 resolution levels: more than `ims.max_levels`'s default of 64."""
    path = directory / "many_levels.ims"
    with h5py.File(path, "w", libver="latest") as f:
        _imaris(f, levels=MAX_LEVELS + 1)
    return path


def many_channels(directory: Path) -> Path:
    """An Imaris file of 1025 channels: more than `ims.max_channels`'s default of 1024."""
    path = directory / "many_channels.ims"
    with h5py.File(path, "w", libver="latest") as f:
        _imaris(f, channels=MAX_CHANNELS + 1)
    return path


def large_color_table(directory: Path) -> Path:
    """An Imaris file whose one channel's ColorTable is a dataset of 2^24 + 1 1-character strings
    (spaces), its ColorMode TableColor: more bytes of color tables than `ims.max_color_tables`'s
    default of 2^24."""
    path = directory / "large_color_table.ims"
    with h5py.File(path, "w", libver="latest") as f:
        _imaris(f)
        g = f.create_group("DataSetInfo/Channel 0")
        g.attrs["ColorMode"] = _text("TableColor")
        g.attrs["ColorTableLength"] = _text("4")
        g.create_dataset("ColorTable", data=np.full((MAX_COLOR_TABLES + 1, 1), b" ", dtype="S1"))
    return path


def many_objects(directory: Path) -> Path:
    """An Imaris file of one image and 100006 named datatypes in a group `Types` (objects the walk
    reaches, which the layout does not read): more objects than `ims.max_objects`'s default of
    100000, and 5 for the one Data dataset."""
    path = directory / "many_objects.ims"
    with h5py.File(path, "w", libver="latest") as f:
        _imaris(f)
        types = f.create_group("Types")
        for i in range(MAX_OBJECTS + 6):
            types[f"{i}"] = np.dtype("i1")
    return path


def deep_groups(directory: Path) -> Path:
    """An Imaris file of one image and a group `Deep` of 65 groups nested one in another: objects more
    than `ims.walk_depth`'s default of 64 links deep."""
    path = directory / "deep_groups.ims"
    with h5py.File(path, "w", libver="latest") as f:
        _imaris(f)
        g: h5py.Group = f
        for i in range(WALK_DEPTH + 1):
            g = g.create_group("Deep" if i == 0 else f"g{i}")
    return path


def many_rounds(directory: Path) -> Path:
    """An Imaris file (the earliest format) of one image and 5 groups nested one in another, each of
    900 attributes of 1 KiB written in turn: each object header of 900 blocks, whose blocks the walk
    reads one after another, one group's header after its parent's, more than `ims.max_rounds`'s
    default of 4096 rounds of dependent reads in all."""
    path = directory / "many_rounds.ims"
    with h5py.File(path, "w", libver="earliest") as f:
        _imaris(f)
        groups = []
        parent: h5py.Group = f
        for i in range(5):
            parent = parent.create_group(f"g{i}")
            groups.append(parent)
        value = np.zeros(128)
        for i in range(900):
            for group in groups:
                group.attrs[f"a{i}"] = value
    return path
