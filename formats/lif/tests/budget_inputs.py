"""Inputs of the cases of formats/lif/tests/budgets.json that no fixture is: each public function writes
its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`make`), with the LIF fixtures' writer; the private ones are their helpers."""

import sys
from functools import cache
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from types import ModuleType

import paths


@cache
def _writer() -> ModuleType:
    """formats/lif/generators/write_fixtures.py, under a name of its own (its dataclasses look their module
    up)."""
    spec = spec_from_file_location("lif_write_fixtures", paths.of("lif").generators / "write_fixtures.py")
    assert spec is not None
    assert spec.loader is not None
    module = module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def image_of_1025_channels(directory: Path) -> Path:
    """A LIF of one uint8 image of 1 × 1 pixel and 1025 channels: 1025 ChannelDescription elements, past
    `lif.max_channels`'s default, 1024."""
    w = _writer()
    path = directory / "channels.lif"
    path.write_bytes(w.Lif("channels.lif", [w.Img("plane", "cxy", {"c": 1025, "x": 1, "y": 1})]).build())
    return path


def image_of_17_dimensions(directory: Path) -> Path:
    """A LIF of one 4 × 3 uint8 image with 15 more dimensions of 1 element each (the writer's `repeated`): 17
    DimensionDescription elements, past `lif.max_dimensions`'s default, 16."""
    path = directory / "dimensions.lif"
    path.write_bytes(_writer().repeated(dict.fromkeys(range(20, 35), 1)))
    return path
