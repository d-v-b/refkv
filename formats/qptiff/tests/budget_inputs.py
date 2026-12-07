"""Inputs of the cases of formats/qptiff/tests/budgets.json that no fixture is: each function writes
its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`make`)."""

from pathlib import Path

import numpy as np
import pytest

DESCRIPTION = (
    '<?xml version="1.0" encoding="utf-16"?>\n<PerkinElmer-QPI-ImageDescription>\n'
    "  <DescriptionVersion>2</DescriptionVersion>\n  <ImageType>FullResolution</ImageType>\n"
    "  <Name>DAPI</Name>\n</PerkinElmer-QPI-ImageDescription>"
)


def pointers(directory: Path) -> Path:
    """A QPTIFF of one fluorescence channel whose IFD has one SubIFD, an IFD 1 level below the main
    chain, and a private tag of field type IFD whose offset, 1, is in the header: an offset tried
    that leads to no IFD. The profile reads both for the IR alone."""
    tifffile = pytest.importorskip("tifffile")
    path = directory / "pointers.qptiff"
    pixels = np.arange(32 * 32, dtype=np.uint8).reshape(32, 32)
    with tifffile.TiffWriter(path) as tif:
        tif.write(pixels, photometric="minisblack", tile=(16, 16), software="PerkinElmer-QPI", metadata=None,
                  description=DESCRIPTION, subifds=1, extratags=[(50001, 13, 1, 1, True)])
        tif.write(pixels[::2, ::2], photometric="minisblack", tile=(16, 16), metadata=None)
    return path
