"""Inputs of the cases of formats/vsi/tests/budgets.json that no fixture is: each public function writes
its slide (the .vsi file and its tile files beside it) into the directory it is given and returns the
.vsi file's path (python/tests/ir/test_format_budgets.py, `make`), with the VSI fixtures' writer; the
private ones are their helpers."""

import sys
from functools import cache
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from types import ModuleType

import paths


@cache
def _writer() -> ModuleType:
    """formats/vsi/generators/write_fixtures.py."""
    spec = spec_from_file_location("vsi_write_fixtures", paths.of("vsi").generators / "write_fixtures.py")
    assert spec is not None
    assert spec.loader is not None
    module = module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def tiles_of_17_coordinates(directory: Path) -> Path:
    """A slide of one raw uint8 stack of 24 × 16 pixels in tiles of 8 × 8, whose tile records have 15
    coordinates of size 1 after x and y: 17 coordinates per tile, past `vsi.max_coordinates`'s default,
    16."""
    w = _writer()
    w.Slide("coordinates", [w.Stack(10002, "s", width=24, height=16, tile=(8, 8), seed=30, extra_coords=15)]).write(
        directory, expected=False)
    return directory / "coordinates.vsi"

