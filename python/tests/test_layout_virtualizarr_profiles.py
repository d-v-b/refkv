"""The layout `refkv.experimental-virtualizarr` finds its profiles by discovery: each its format's
`virtualizarr` module (`refkv.formats.<m>.virtualizarr`), whose `write` presents its inputs."""

import importlib
import pkgutil
import subprocess
import sys
from pathlib import Path
from types import ModuleType

import paths
import pytest

import refkv.formats
from refkv.build import read
from refkv.layouts import virtualizarr
from refkv.layouts.virtualizarr import VirtualiZarr, writers
from refkv.profiles import REGISTRY


def _found() -> dict[str, ModuleType]:
    """Each profile's writer module, found here by a walk of the packages' directories: a module of
    `refkv.layouts.virtualizarr` named for the profile, or its format's `virtualizarr` module."""
    found = {info.name: importlib.import_module(f"{virtualizarr.__name__}.{info.name}")
             for info in pkgutil.iter_modules(virtualizarr.__path__) if not info.name.startswith("_")}
    for profile in (str(e["name"]) for e in REGISTRY):
        module = profile.replace("-", "_")
        if (Path(refkv.formats.__path__[0]) / module / "virtualizarr.py").is_file():
            found[profile] = importlib.import_module(f"refkv.formats.{module}.virtualizarr")
    return found


def test_profiles() -> None:
    """The layout reads version 0 of each profile a writer module is found for, and gives each its
    module's `write`; a module whose name starts with `_` is no profile."""
    found = _found()
    assert found
    assert dict(VirtualiZarr().formats) == {name: frozenset({0}) for name in found}
    assert dict(writers()) == {name: m.write for name, m in found.items()}


def test_each_writer_module_imports_first() -> None:
    """Each writer module imports first, in a fresh interpreter, before anything has found the
    writers: it imports what they share, and so the layout's package, which finds them only when
    asked for them."""
    for module in _found().values():
        code = f"import {module.__name__}, refkv.layouts.virtualizarr as v; assert v.writers()"
        subprocess.run([sys.executable, "-c", code], check=True)


def test_unpresented_profile() -> None:
    """An input of a profile no module is named for is a ValueError."""
    npy = next(p for p in sorted(paths.of("npy").fixtures.iterdir()) if p.suffix == ".npy")
    unpresented = r"refkv\.experimental-virtualizarr presents no npy input"
    with read(str(npy)) as parsed, pytest.raises(ValueError, match=unpresented):
        VirtualiZarr().write([parsed], {"nonfinite": "token"})
