"""What the layout `refkv.virtualizarr` decides of a netCDF3 file (refkv.formats.netcdf3.virtualizarr) where
VirtualiZarr's `NetCDF3Parser` fails or keeps what no reader decodes; python/tests/test_layout_virtualizarr.py
compares the rest with that parser."""

import base64
import dataclasses
import importlib.util
import json
import struct
import sys
from types import ModuleType
from typing import Any, cast

import numpy as np
import paths
import pytest

from refkv.build import Parsed, read
from refkv.errors import Rejected
from refkv.formats.netcdf3.virtualizarr import write


def _writer() -> ModuleType:
    """The netCDF3 fixture writer (formats/netcdf3/generators/write_fixtures.py)."""
    path = paths.of("netcdf3").generators / "write_fixtures.py"
    spec = importlib.util.spec_from_file_location("netcdf3_writer", path)
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module  # its dataclasses look their module up
    spec.loader.exec_module(module)
    return module


def _documents(parsed: Parsed) -> dict[str, Any]:
    return {k.removesuffix("zarr.json").rstrip("/"): json.loads(cast("bytes", v))
            for k, v in write(parsed, True).items() if k.endswith("zarr.json")}


def _float64(value: float) -> str:
    return base64.standard_b64encode(struct.pack("<d", value)).decode()


def test_a_fill_value_is_the_attribute_s_or_what_netcdf_reads(tmp_path):
    """Each variable's fill value and `_FillValue` attribute, by its type and its `_FillValue`: the
    value in the variable's type and the form xarray's backend decodes; or, where there is no such
    form or the type does not hold it, the type's default, and the attribute left out where it has
    no form."""
    w = _writer()
    default = 15.0 * 2**119  # netCDF-C's NC_FILL_FLOAT and NC_FILL_DOUBLE
    # (variable's type, _FillValue's type and value, or None; its fill value, its attribute or None)
    cases: list[tuple[int, tuple[int, object] | None, object, object]] = [
        (w.SHORT, None, 0, None),
        (w.DOUBLE, None, 0.0, None),
        (w.CHAR, None, "", None),
        (w.SHORT, (w.SHORT, -5), -5, -5),
        (w.SHORT, (w.DOUBLE, 7.0), 7, 7),
        (w.SHORT, (w.INT, 100000), -32767, 100000),
        (w.SHORT, (w.DOUBLE, 1.5), -32767, None),
        (w.SHORT, (w.DOUBLE, float("inf")), -32767, None),
        (w.SHORT, (w.DOUBLE, 1e300), -32767, None),
        (w.UINT64, (w.DOUBLE, 1e19), 10**19, 10**19),
        (w.INT, (w.INT, [1, 2]), -2147483647, None),
        (w.INT, (w.CHAR, "x"), -2147483647, None),
        (w.FLOAT, (w.INT, 3), 3.0, _float64(3.0)),
        (w.FLOAT, (w.DOUBLE, 1e300), "Infinity", _float64(1e300)),
        (w.DOUBLE, (w.DOUBLE, float("-inf")), "-Infinity", _float64(float("-inf"))),
        (w.DOUBLE, (w.DOUBLE, [1.0, 2.0]), default, None),
        (w.CHAR, (w.CHAR, "x"), "eA==", None),
        (w.CHAR, (w.CHAR, "\0"), "", None),
        (w.CHAR, (w.CHAR, "xy"), "", None),
        (w.CHAR, (w.BYTE, 1), "", None),
    ]
    path = tmp_path / "fills.nc"
    path.write_bytes(w.File(5, [("n", 1)], [], [
        w.Var(f"v{i}", ["n"], kind, np.array([b"a"], "S1") if kind == w.CHAR else [1],
              [] if given is None else [("_FillValue", *given)])
        for i, (kind, given, _, _) in enumerate(cases)]).bytes())
    with read(str(path)) as parsed:
        documents = _documents(parsed)
    for i, (kind, given, fill, attribute) in enumerate(cases):
        doc = documents[f"v{i}"]
        assert (doc["fill_value"], doc["attributes"].get("_FillValue")) == (fill, attribute), (kind, given)


def test_the_first_variable_and_attribute_a_node_can_have_are_kept():
    """Of a file of names refkv does not present: the variables a Zarr node may be named as, the first
    of a name, and the attributes that declare no convention, the first of a name."""
    with read(str(paths.of("netcdf3").fixtures / "netcdf3_unpresented.nc")) as parsed:
        documents, found = _documents(parsed), parsed.description
    given = [a for a in found["attributes"] if a["name"] == "ok"]
    assert len(given) > 1
    assert documents[""]["attributes"] == {"ok": given[0]["value"]}
    names = {v["name"] for v in found["variables"] if isinstance(v["name"], str)}
    assert set(documents) - {""} == {n for n in names if n not in ("", ".", "..", "zarr.json", "refkv_source")
                                     and "/" not in n and not n.startswith("__")}


@pytest.mark.parametrize("kept", [False, True], ids=["no description", "a description without a grid"])
def test_a_file_whose_units_the_ir_does_not_describe_is_rejected(monkeypatch, kept):
    """Past the limits of the IR's descriptions a source keeps none, or an array keeps no grid."""
    with read(str(paths.of("netcdf3").fixtures / "netcdf3_classic.nc")) as parsed:
        stored = parsed.ir.stored_arrays()
        arrays = tuple(dataclasses.replace(a, grid=None, chains=()) for a in stored.arrays) if kept else ()
        stored = dataclasses.replace(stored, arrays=arrays, undescribed=not kept)
        monkeypatch.setattr(type(parsed.ir), "stored_arrays", lambda _: stored)
        with pytest.raises(Rejected, match="does not describe the units"):
            write(parsed, True)
