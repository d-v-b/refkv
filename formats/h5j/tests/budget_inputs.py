"""Inputs of the cases of formats/h5j/tests/budgets.json that no fixture is: each public function writes
its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`past`)."""

from pathlib import Path

import h5py
import numpy as np

# the default of `h5j.max_channels` (rust/refkv-core/src/formats/h5j/schema.json, `limits`)
MAX_CHANNELS = 1024


def many_channels(directory: Path) -> Path:
    """An HDF5 file (the earliest format, as the H5J writers make) of a group `Channels` of 1025
    datasets `Channel_<n>` of 4 bytes: more channels than `h5j.max_channels`'s default of 1024 (with
    the limit raised, the HDF5 profile's, as none of them holds video)."""
    path = directory / "many_channels.h5j"
    with h5py.File(path, "w", libver="earliest") as f:
        g = f.create_group("Channels")
        for n in range(MAX_CHANNELS + 1):
            g.create_dataset(f"Channel_{n}", data=np.zeros(4, dtype=np.uint8))
    return path
