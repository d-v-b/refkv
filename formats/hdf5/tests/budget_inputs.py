"""Inputs of the cases of formats/hdf5/tests/budgets.json that no fixture is: each function writes
its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`layouts`)."""

from pathlib import Path

import pytest


def soft_link_chain(directory: Path) -> Path:
    """An HDF5 file of the groups g0, g1 and g2, each but the last with a soft link `next` to the one
    after: its own nodes 1 group deep, its links presenting g2 3 groups deep."""
    h5py = pytest.importorskip("h5py")
    path = directory / "chain.h5"
    with h5py.File(path, "w") as f:
        for i in range(3):
            group = f.create_group(f"g{i}")
            if i < 2:
                group["next"] = h5py.SoftLink(f"/g{i + 1}")
    return path
