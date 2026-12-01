"""Helpers shared by the test modules (a plain module: test modules import it, not conftest)."""

from functools import cache
from pathlib import Path

import paths
import xarray as xr
from obspec_utils.registry import ObjectStoreRegistry
from obstore.store import LocalStore
from virtualizarr import open_virtual_dataset
from virtualizarr.parsers import HDFParser

from refkv.build import NoIrError, Parsed, read
from refkv.errors import Rejected
from refkv.uri import file_uri


@cache
def accepted_fixtures() -> tuple[tuple[Path, Parsed], ...]:
    """Each fixture of a fixture directory (tools/paths.py) that its profile accepts, with what `read` made of it,
    closed (its profile, IR and description stay readable): read once a session, for the tests
    that check something of every fixture. A fixture directory holds files of other profiles too,
    such as an ND2 file's NumPy sidecars, so a test groups them by `Parsed.profile`."""
    out = []
    for path in (p for d in paths.fixture_dirs() for p in sorted(paths.of(d).fixtures.iterdir())):
        if "reject" in path.name or path.name.startswith("."):
            continue
        try:
            with read(str(path)) as p:
                out.append((path, p))
        except (Rejected, NoIrError):  # a fixture its profile refuses, or an input with no IR
            continue
    return tuple(out)


def zarrify(path, loadable_variables=("time", "lat", "lon")) -> xr.Dataset:
    registry = ObjectStoreRegistry({"file://": LocalStore()})
    return open_virtual_dataset(
        url=file_uri(path),
        registry=registry,
        parser=HDFParser(),
        loadable_variables=list(loadable_variables),
    )
