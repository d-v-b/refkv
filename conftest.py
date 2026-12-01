"""The fixtures and hooks of the repository's tests: the package's, python/tests, and each format's,
formats/<p>/tests (pyproject.toml's testpaths), which share them wherever their modules are.

Every pytest run under the root loads this module, `just sections`' too, whose environment in CI has
no refkv: it imports nothing of refkv, nor a helper module that does."""

import subprocess
import sys
from pathlib import Path

import numpy as np
import pandas as pd
import paths
import pytest
import xarray as xr
import zarr

# zarr-n5, a development dependency, registers an `n5_default` too: the tests read N5 arrays with
# refkv's, as a reader with both installed chooses it.
zarr.config.set({"codecs.n5_default": "refkv.formats.n5.codecs.N5DefaultCodec"})


def make_netcdf(path: Path, t0: int, nt: int = 4) -> xr.Dataset:
    rng = np.random.default_rng(t0)
    ds = xr.Dataset(
        {
            "temp": (("time", "lat", "lon"), rng.standard_normal((nt, 30, 40)).astype("f4")),
            "mask": (("lat", "lon"), (rng.random((30, 40)) > 0.5).astype("i1")),
        },
        coords={
            "time": pd.date_range("2000-01-01", periods=nt, freq="D") + pd.Timedelta(days=t0),
            "lat": np.linspace(-90, 90, 30),
            "lon": np.linspace(0, 360, 40, endpoint=False),
        },
        attrs={"title": "synthetic", "source": f"file {t0}"},
    )
    ds["temp"].attrs = {"units": "K", "long_name": "temperature"}
    enc = {
        "temp": {"chunksizes": (1, 15, 20), "zlib": True, "shuffle": True, "complevel": 4},
        "mask": {"chunksizes": (10, 10)},
    }
    ds.to_netcdf(path, engine="h5netcdf", encoding=enc)
    return ds


@pytest.fixture
def netcdf_files(tmp_path: Path) -> tuple[list[Path], xr.Dataset]:
    files = [tmp_path / f"f{i}.nc" for i in range(3)]
    expected = xr.concat([make_netcdf(p, 4 * i) for i, p in enumerate(files)], dim="time")
    return files, expected


@pytest.fixture(scope="session")
def probes(tmp_path_factory: pytest.TempPathFactory) -> Path:
    """The round-3 probes at the tests' sizes (python/tests/ir/gen_probes.py --small)."""
    out = tmp_path_factory.mktemp("probes")
    subprocess.run([sys.executable, str(paths.PYTHON_TESTS / "ir" / "gen_probes.py"), str(out), "--small"],
                   cwd=paths.ROOT, check=True, capture_output=True)
    return out


@pytest.fixture(scope="session")
def ims_probes(tmp_path_factory: pytest.TempPathFactory) -> Path:
    """The IMS probes at the tests' sizes (python/tests/ir/gen_ims_probes.py --small)."""
    out = tmp_path_factory.mktemp("ims_probes")
    p = subprocess.run([sys.executable, str(paths.PYTHON_TESTS / "ir" / "gen_ims_probes.py"), str(out), "--small"],
                       cwd=paths.ROOT, capture_output=True, text=True, check=False)
    if p.returncode:
        raise RuntimeError(f"gen_ims_probes.py failed: {p.stderr[-2000:]}")
    return out


# The modules whose tests start a JVM (bioio-bioformats'), which run last: on x86-64 Linux, h5py's
# writes crash a process in which a JVM runs, so no test that writes HDF5 runs after one starts.
# Each by its file name, wherever its directory is.
JVM = ("test_vsi.py", "test_vsi_stored.py", "test_virtualize_ome_zarr.py")


def pytest_collection_modifyitems(items: list[pytest.Item]) -> None:
    items.sort(key=lambda item: item.path.name in JVM)  # stable: the order is otherwise kept
