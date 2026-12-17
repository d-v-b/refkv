"""Inputs of the cases of formats/nrrd/tests/budgets.json that no fixture is: each public function
writes its file into the directory it is given and returns its path
(python/tests/ir/test_format_budgets.py, the inputs past a limit's default, `past`)."""

from pathlib import Path

import paths

# the defaults of the NRRD profile's limits these inputs pass
# (rust/refkv-core/src/formats/nrrd/schema.json, `limits`)
MAX_HEADER = 1 << 24
MAX_SKIP = 1 << 24


def long_header(directory: Path) -> Path:
    """nrrd_raw_uint8_2d with a comment line after its magic, its header more than `nrrd.max_header`'s
    default of 2^24 bytes."""
    raw = paths.fixture("nrrd/nrrd_raw_uint8_2d.nrrd").read_bytes()
    magic, rest = raw.split(b"\n", 1)
    path = directory / "f.nrrd"
    path.write_bytes(magic + b"\n#" + b"x" * MAX_HEADER + b"\n" + rest)
    return path


def long_line_skip(directory: Path) -> Path:
    """nrrd_line_skip, its first skipped line more than `nrrd.max_skip`'s default of 2^24 bytes."""
    raw = paths.fixture("nrrd/nrrd_line_skip.nrrd").read_bytes()
    header, data = raw.split(b"\n\n", 1)
    path = directory / "f.nrrd"
    path.write_bytes(header + b"\n\n" + b"x" * MAX_SKIP + data)
    return path
