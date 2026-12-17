"""Inputs of the cases of formats/envi/tests/budgets.json that no fixture is: each public function
writes its files into the directory it is given and returns the header file's path
(python/tests/ir/test_format_budgets.py, the inputs past a limit's default, `past`)."""

from pathlib import Path

import paths

# the default of the ENVI profile's limit `envi.max_header`
# (rust/refkv-core/src/formats/envi/schema.json, `limits`)
MAX_HEADER = 1 << 24


def long_header(directory: Path) -> Path:
    """envi_bsq_uint8's header and data files, its header file ending in a line of spaces, more than
    `envi.max_header`'s default of 2^24 bytes."""
    header = paths.fixture("envi/envi_bsq_uint8.hdr").read_bytes()
    path = directory / "f.hdr"
    path.write_bytes(header + b" " * MAX_HEADER + b"\n")
    (directory / "f").write_bytes(paths.fixture("envi/envi_bsq_uint8").read_bytes())
    return path
