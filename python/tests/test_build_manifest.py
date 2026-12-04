"""The manifest (spec/stored-array.md §4.3
<https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#43-the-manifest>): for every fixture
refkv reads, a row for each unit of the chunk map, whose parts are the bytes `Parsed.unit` gives and
whose origins and shapes tile the array; and each deflated NPZ member's rows decoded to the array
NumPy reads."""

import math
import zipfile
import zlib
from pathlib import Path

import numpy as np
import paths
import pytest

from refkv.build import Parsed, Part, Ref, Shared, read
from refkv.errors import Rejected

pa = pytest.importorskip("pyarrow")

# words DuckDB, polars' SQL or another SQL reader reserves, which no column or field may be named
RESERVED = {"array", "offset", "range", "order", "group", "select", "from", "where", "table", "end", "values"}
LARGEST = 3_000_000  # bytes: the fixture files read here, to keep the test quick


def fixtures(fmt: str) -> list[Path]:
    """The fixtures of format `fmt` that are inputs: files under LARGEST bytes and directories."""
    return [f for f in sorted(paths.of(fmt).fixtures.glob("*")) if "reject" not in f.name
            and not f.name.startswith(".") and f.suffix not in (".md", ".txt", ".json", ".py")
            and (f.is_dir() or f.stat().st_size <= LARGEST)]


def names(t: pa.DataType) -> set[str]:
    """Every field name in a type, nested."""
    if pa.types.is_struct(t):
        return {t.field(k).name for k in range(t.num_fields)} | {n for k in range(t.num_fields)
                                                                 for n in names(t.field(k).type)}
    if pa.types.is_large_list(t) or pa.types.is_list(t):
        return names(t.value_type)
    return set()


def held(p: Parsed, part: Part) -> bytes:
    """A unit's part's bytes: a range of a source, or the shared bytes of a recipe."""
    if isinstance(part, Ref):
        return p.bytes((part.source, part.offset, part.length))
    assert isinstance(part, Shared), part
    return part.data


def check(p: Parsed) -> int:
    """The manifest's rows against the chunk map's units: the count of rows checked."""
    table = pa.table(p.manifest())
    assert table.schema.metadata == {b"refkv.manifest": b"0"}
    assert not (set(table.schema.names) | {n for f in table.schema for n in names(f.type)}) & RESERVED
    stored = p.ir.stored_arrays()
    rows = table.to_pylist()
    units = [(a, u) for k, a in enumerate(stored.arrays) if a.grid is not None for u in p.ir.units(k)]
    assert len(rows) == len(units)
    cells: dict[int, int] = {}
    for (a, u), row in zip(units, rows, strict=True):
        assert a.shape is not None
        assert (row["path"], row["array_index"], tuple(row["coords"])) == (a.path, a.index, u.coords)
        assert len(row["origin"]) == len(row["shape"]) == len(row["unit_shape"]) == len(a.shape)
        assert all(0 < n <= m for n, m in zip(row["shape"], row["unit_shape"], strict=True))
        assert all(o + n <= m for o, n, m in zip(row["origin"], row["shape"], a.shape, strict=True))
        cells[id(a)] = cells.get(id(a), 0) + math.prod(row["shape"])
        assert row["nbytes"] == sum(x["length"] for x in row["parts"])
        if row["decoded_from"] is not None:
            assert all(x["object"] is None and x["data"] is None for x in row["parts"])
            continue
        want = b"".join(held(p, r) for r in p.unit(u).parts)
        got = b"".join(x["data"] if x["data"] is not None else
                       p.bytes((p.object_source(x["object"]), x["start"], x["length"])) for x in row["parts"])
        assert got == want, (row["path"], row["coords"])
    for a in stored.arrays:  # every element in exactly one unit, or in none where the grid is sparse
        if a.grid is not None and a.shape is not None and id(a) in cells:
            n = math.prod(a.shape)
            assert cells[id(a)] == n or (a.grid.sparse is not None and cells[id(a)] < n)
    return len(rows)


@pytest.mark.parametrize("fmt", paths.names())
def test_manifest_rows_are_the_chunk_maps_units(fmt):
    read_any = False
    for f in fixtures(fmt):
        try:
            parsed = read(f, scope=None if f.is_dir() else str(f.parent))
        except Rejected:  # inputs refkv refuses, which their own tests check
            continue
        with parsed as p:
            check(p)
            read_any = True
    if not read_any:
        pytest.skip(f"refkv reads no {fmt} fixture under {LARGEST} bytes")


def test_a_deflated_npz_members_rows_decode_to_its_array():
    path = paths.of("npy").fixtures / "npz_compressed.npz"
    members = [n.removesuffix(".npy") for n in zipfile.ZipFile(path).namelist()]
    arrays = np.load(path)
    seen = 0
    with read(path) as p:
        for row in pa.table(p.manifest()).to_pylist():
            d = row["decoded_from"]
            assert d["transform"] == "deflate"
            stream = zlib.decompressobj(-15).decompress(p.bytes((p.object_source(d["object"]), d["start"],
                                                                 d["length"])))
            assert len(stream) == d["size"]
            got = b"".join(stream[x["start"]:x["start"] + x["length"]] for x in row["parts"])
            a = arrays[members[int(row["path"].split("/")[1])]]
            assert got == a.tobytes(order="A")
            seen += 1
    assert seen == 7


def test_object_source_refuses_a_key_the_run_did_not_list():
    with read(paths.of("npy").fixtures / "npy_c_float64.npy") as p, pytest.raises(ValueError, match="not among"):
        p.object_source("elsewhere")
