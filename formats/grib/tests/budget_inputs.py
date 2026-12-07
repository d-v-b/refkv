"""Inputs of the GRIB budget tests (python/tests/ir/test_format_budgets.py) that no fixture is: each
function writes its files into the directory it is given and returns the GRIB file's path."""

from pathlib import Path

import paths


def indexed(directory: Path) -> Path:
    """grib_simple's message, with a NOAA index beside it that lists its offset (formats/grib/spec.md
    §8.2 <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#82-finding-the-messages>)."""
    path = directory / "f.grib2"
    path.write_bytes(paths.fixture("grib/grib_simple.grib2").read_bytes())
    (directory / "f.grib2.idx").write_text("1:0:d=2026102900:X:surface:anl:\n")
    return path
