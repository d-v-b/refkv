"""refkv's drop-in for VirtualiZarr's HDFParser (`refkv.formats.hdf5.virtualizarr_parser`), as
`refkv.experimental_virtualizarr.HDFParser`. conformance/virtualizarr compares it with
VirtualiZarr's own on more files."""

from typing import Any

import h5py
import numpy as np
import pytest
import virtualizarr.parsers
import zarr
from obspec_utils.registry import ObjectStoreRegistry
from obstore.store import LocalStore
from virtualizarr import open_virtual_dataset

from refkv.experimental_virtualizarr import HDFParser


@pytest.fixture
def registry():
    return ObjectStoreRegistry({"file://": LocalStore(prefix="/")})


def tree(group):
    """A ManifestGroup's arrays and groups, by name, at every level."""
    return sorted(group.arrays), {k: tree(v) for k, v in group.groups.items()}


def test_hdf_parser(tmp_path, registry):
    """The drop-in presents a file's arrays and groups as VirtualiZarr's HDFParser does, given the
    same options: `group` with or without its leading `/`, and `drop_variables`, which names datasets
    and groups of that group alone; `reader_factory` is taken and changes nothing."""
    path = tmp_path / "twice.h5"
    with h5py.File(path, "w") as f:
        f.create_dataset("p", data=np.arange(4.0), chunks=(2,))
        f.create_dataset("q", data=np.arange(3.0))
        f.create_group("g").create_dataset("p", data=np.arange(2.0))
        f.create_group("h").create_dataset("r", data=np.arange(5.0))
    url = path.as_uri()
    combinations: list[dict[str, Any]] = [{}, {"drop_variables": ["p", "h"]}, {"group": "g"}, {"group": "/g"},
                                          {"group": "/"}, {"group": "."}, {"group": "./g/"},
                                          {"group": "g", "drop_variables": ["p"]},
                                          {"reader_factory": None}]
    for options in combinations:
        ours = HDFParser(**options)(url, registry)
        theirs = virtualizarr.parsers.HDFParser(**{k: v for k, v in options.items() if k != "reader_factory"})(
            url, registry)
        assert tree(ours._group) == tree(theirs._group), options
    p = zarr.open_array(HDFParser()(url, registry), path="p", mode="r", zarr_format=3)
    np.testing.assert_array_equal(p[...], np.arange(4.0))
    with open_virtual_dataset(url, registry=registry, parser=HDFParser(drop_variables=["p"])) as vds:
        assert set(vds.variables) == {"q"}


def test_hdf_parser_with_links_and_references_raises():
    with pytest.raises(NotImplementedError, match="links_and_references=True"):
        HDFParser(links_and_references=True)
