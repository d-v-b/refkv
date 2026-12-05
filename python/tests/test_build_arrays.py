"""The arrays table (spec/stored-array.md §4.4
<https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#44-the-arrays-table>): for every fixture
refkv reads, a row for each stored array, units or none, whose shape, axes, element size, stored
type, grid and fill value are its description's, the fill's bytes, given or read from the range the
row names, the description's, and whose (path, array_index) every manifest row joins to (the table's
own refusal is the Rust core's test)."""

import base64
import json

import paths
import pytest
from test_build_manifest import LARGEST, RESERVED, fixtures, names

from refkv.build import Parsed, read
from refkv.errors import Rejected
from refkv.ir import Kind
from refkv.ir.stored import Each, ElementPlace, ExtentPlace, Given, Source, StoredArray, Value

pa = pytest.importorskip("pyarrow")


def fill_bytes(p: Parsed, a: StoredArray) -> bytes | str | None:
    """The fill as its description gives it: None, "format_default", or its bytes."""
    f = a.fill
    if f is None or f == "format_default":
        return f
    assert isinstance(f, Given)
    if isinstance(f.param, Value):
        assert isinstance(f.param.value, str), f.param
        return base64.b64decode(f.param.value)
    assert isinstance(f.param, Source)
    place = f.param.place
    if isinstance(place, ExtentPlace):
        return p.bytes((p.object_source(place.object), place.offset, place.length))
    assert isinstance(place, ElementPlace)
    span = p.span(place.element, place.member)
    o, n = place.range if place.range is not None else (0, span.length)
    return p.bytes((span.source, span.offset + o, n))


def row_fill(p: Parsed, fill: dict | None) -> bytes | str | None:
    """The fill as a row gives it, exactly one of its three set."""
    if fill is None:
        return None
    given = [fill["format_default"], fill["value"] is not None, fill["place"] is not None]
    assert sum(given) == 1, fill
    if fill["format_default"]:
        return "format_default"
    if fill["value"] is not None:
        return fill["value"]
    at = fill["place"]
    assert at["decoded_from"] is None, at  # no fixture's fill is in a derived space
    return p.bytes((p.object_source(at["object"]), at["start"], at["length"]))


def name(p: Parsed, e: int) -> tuple[bool, str]:
    """Whether an element is in an object of a store, and its path below the nearest object at or
    above it, each name the IR made from a source's text (ending in `~`, its index after it) as that
    text."""
    parts = []
    while e != 0 and p.ir.kind(e) != Kind.OBJECT:
        full, stem = p.ir.name(e), p.ir.name(e).rstrip("0123456789")
        if stem.endswith("~") and stem != full:
            stem = stem[:-1].replace("%2F", "/").replace("%7E", "~").replace("%25", "%")
            full = stem
        parts.append(full)
        e = p.ir.parent(e)
    return e != 0, "/".join(reversed(parts))


def row_units(a: StoredArray) -> list[dict] | None:
    """A description's grid's axes as a row's `grid.units` gives them."""
    if a.grid is None:
        return None
    return [{"length": ax.length, "runs": None} if isinstance(ax, Each) else
            {"length": None, "runs": [{"length": r, "count": 1} if isinstance(r, int) else
                                      {"length": r[0], "count": r[1]} for r in ax.runs]}
            for ax in a.grid.axes]


def check(p: Parsed) -> int:
    """The arrays table's rows against the descriptions: the count of rows checked."""
    table = pa.table(p.arrays())
    assert table.schema.metadata == {b"refkv.arrays": b"0"}
    assert not (set(table.schema.names) | {n for f in table.schema for n in names(f.type)}) & RESERVED
    stored = p.ir.stored_arrays()
    rows = table.to_pylist()
    assert len(rows) == len(stored.arrays)
    stored_types = {(r["path"], r["array_index"]): r["stored_type"] for r in pa.table(p.manifest()).to_pylist()}
    for a, row in zip(stored.arrays, rows, strict=True):
        assert (row["path"], row["array_index"]) == (a.path, a.index)
        assert row["shape"] == (None if a.shape is None else list(a.shape))
        assert row["axes"] == (None if a.axes is None else list(a.axes))
        assert (row["item_bits"], row["pad_from"]) == (a.item_bits, a.pad_from)
        assert (row["stored_type"] is None) == (a.stored_type is None)
        if (a.path, a.index) in stored_types:
            assert row["stored_type"] == stored_types[(a.path, a.index)]
        if row["stored_type"] is not None:
            json.loads(row["stored_type"])
        if a.grid is None:
            assert row["grid"] is None
        else:
            assert row["grid"] == {"units": row_units(a), "edge": a.grid.edge, "sparse": a.grid.sparse is not None}
        assert row_fill(p, row["fill"]) == fill_bytes(p, a), a.path
        in_object, below = name(p, a.element)
        assert (row["object"] is not None, row["name"]) == (in_object, below), a.path
        if row["object"] is not None:
            p.object_source(row["object"])
    keys = {(r["path"], r["array_index"]) for r in rows}
    assert len(keys) == len(rows)
    assert stored_types.keys() <= keys
    return len(rows)


@pytest.mark.parametrize("fmt", paths.names())
def test_the_arrays_table_gives_each_descriptions_facts(fmt):
    rows = 0
    for f in fixtures(fmt):
        try:
            parsed = read(f, scope=None if f.is_dir() else str(f.parent))
        except Rejected:  # inputs refkv refuses, which their own tests check
            continue
        with parsed as p:
            rows += check(p)
    if not rows:
        pytest.skip(f"no {fmt} fixture under {LARGEST} bytes that refkv reads describes an array")


def test_a_store_arrays_object_is_its_key_and_its_name_the_sources(tmp_path):
    (tmp_path / ".zgroup").write_text(json.dumps({"zarr_format": 2}))
    (tmp_path / "a~b").mkdir()
    (tmp_path / "a~b" / ".zarray").write_text(json.dumps({
        "zarr_format": 2, "shape": [4], "chunks": [2], "dtype": "<u2", "compressor": None, "filters": None,
        "fill_value": 7, "order": "C"}))
    (tmp_path / "a~b" / "0").write_bytes(b"\x01\x00\x02\x00")
    with read(tmp_path) as p:
        (row,) = pa.table(p.arrays()).to_pylist()
        (unit,) = pa.table(p.manifest()).to_pylist()
    assert (row["path"], row["object"], row["name"]) == ("a%7Eb~0/.zarray", "a~b/.zarray", "")
    assert (unit["path"], unit["array_index"]) == (row["path"], row["array_index"])
    assert row["fill"] == {"format_default": False, "value": b"\x07\x00", "place": None}
    assert row["grid"] == {"units": [{"length": 2, "runs": None}], "edge": "full", "sparse": True}
