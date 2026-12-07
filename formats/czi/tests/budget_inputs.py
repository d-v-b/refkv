"""Inputs of the cases of formats/czi/tests/budgets.json that no fixture is: each public function writes
its file into the directory it is given and returns its path (python/tests/ir/test_format_budgets.py,
`make`), with the CZI fixtures' writer; the private ones are their helpers."""

import sys
from functools import cache
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from types import ModuleType

import paths


@cache
def _writer() -> ModuleType:
    """formats/czi/generators/write_fixtures.py, under the name formats/czi/tests/test_czi.py loads it by
    (its dataclasses look their module up)."""
    spec = spec_from_file_location("czi_write_fixtures", paths.of("czi").generators / "write_fixtures.py")
    assert spec is not None
    assert spec.loader is not None
    module = module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def codec_header_past_2_16_bytes(directory: Path) -> Path:
    """A JPEG subblock whose frame header follows two comment segments of 65537 bytes each: its codec
    header more than 2^16 bytes in, past `czi.max_header`'s default."""
    w = _writer()
    a = w.pixels(0, 16, 8)
    coded = w.jpeg(a)
    comment = b"\xff\xfe" + (65535).to_bytes(2, "big") + bytes(65533)
    path = directory / "long_header.czi"
    path.write_bytes(w.Czi([w.plane(0, 1, 0, 0, 16, 8, stored=a, coded=coded[:2] + 2 * comment + coded[2:])]).build())
    return path


def series_of_65537_images(directory: Path) -> Path:
    """65537 subblocks of 1 × 1 pixel, each of its own scene: 65537 series with an image, past
    `czi.max_images`'s default, 65536 (the fixtures' writer's `too_many_series`)."""
    path = directory / "series.czi"
    path.write_bytes(_writer().too_many_series().build())
    return path


def attachments_65537(directory: Path) -> Path:
    """A subblock of 1 × 1 pixel and 65537 attachments of no data: past `czi.max_attachments`'s default,
    65536."""
    w = _writer()
    attachments = [w.Att(f"A{k}", "BINARY", b"") for k in range(65537)]
    path = directory / "attachments.czi"
    path.write_bytes(w.Czi([w.plane(0, 0, 0, 0, 1, 1)], attachments=attachments).build())
    return path
