"""The manifest (spec/stored-array.md §4.3
<https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#43-the-manifest>): for every fixture
refkv reads, a row for each unit of the chunk map, with its array's facts, its chain's codecs less
those it skips, and parts that are the bytes `Parsed.unit` gives, whose origins and shapes tile the
array; each deflated NPZ member's rows decoded to the array NumPy reads; a value many rows share
held once; and one test for each refusal: the manifest's budget, and `object_source`'s."""

import bz2
import gzip
import json
import math
import zipfile
import zlib
from pathlib import Path

import numpy as np
import paths
import pytest

from refkv.build import Parsed, Part, Ref, Shared, read
from refkv.errors import Rejected
from refkv.ir.stored import Each, Source, Stored, StoredArray, Value

pa = pytest.importorskip("pyarrow")

# words DuckDB, polars' SQL or another SQL reader reserves, which no column or field may be named
RESERVED = {"array", "offset", "range", "order", "group", "select", "from", "where", "table", "end", "values"}
LARGEST = 3_000_000  # bytes: the fixture files read here, to keep the test quick
TILED = 200_000  # elements: the arrays whose tiling is checked element by element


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


def codecs(stored: Stored, a: StoredArray, chain: int | None, skips: int | None) -> list[tuple[str, dict, set, set]]:
    """The codecs a unit's row gives: each one's name, values, places' names and unit parameters'
    names, those its row skips left out."""
    position = chain or 0
    out = []
    for j, c in enumerate(stored.chains[a.chains[position]]):
        if j < 64 and (skips or 0) >> j & 1:
            continue
        values = {n: v.value for n, v in c.parameters.items() if isinstance(v, Value)}
        places = {n for n, v in c.parameters.items() if isinstance(v, Source)}
        unit = {u.name for u in a.unit_parameters if u.chain == position and u.codec == j}
        out.append((c.name, values, places, unit))
    return out


def decoded(p: Parsed, d: dict) -> bytes:
    """What a row's `decoded_from` stream decodes to."""
    raw = p.bytes((p.object_source(d["object"]), d["start"], d["length"]))[d["skip"] or 0:]
    match d["transform"]:
        case "deflate":
            return zlib.decompressobj(-15).decompress(raw)
        case "gunzip":
            return gzip.decompress(raw)
        case "bunzip2":
            return bz2.decompress(raw)
        case "nd2-lv-zlib":
            return zlib.decompress(raw)
    raise AssertionError(f"no fixture's unit is in a {d['transform']} stream")


def check(p: Parsed) -> int:
    """The manifest's rows against the chunk map's units: the count of rows checked."""
    table = pa.table(p.manifest())
    assert table.schema.metadata == {b"refkv.manifest": b"0"}
    assert not (set(table.schema.names) | {n for f in table.schema for n in names(f.type)}) & RESERVED
    stored = p.ir.stored_arrays()
    rows = table.to_pylist()
    units = [(a, u) for k, a in enumerate(stored.arrays) if a.grid is not None for u in p.ir.units(k)]
    assert len(rows) == len(units)
    cover: dict[int, np.ndarray] = {}
    for (a, u), row in zip(units, rows, strict=True):
        assert a.shape is not None
        assert (row["path"], row["array_index"], tuple(row["coords"])) == (a.path, a.index, u.coords)
        assert (row["item_bits"], row["pad_from"]) == (a.item_bits, a.pad_from)
        assert (row["stored_type"] is None) == (a.stored_type is None)
        assert len(row["origin"]) == len(row["shape"]) == len(row["unit_shape"]) == len(a.shape)
        assert a.grid is not None
        assert all(n > 0 for n in row["shape"])
        assert row["unit_shape"] == [ax.length if a.grid.edge == "full" and isinstance(ax, Each) else n
                                     for ax, n in zip(a.grid.axes, row["shape"], strict=True)]
        assert all(o + n <= m for o, n, m in zip(row["origin"], row["shape"], a.shape, strict=True))
        if math.prod(a.shape) <= TILED:
            c = cover.setdefault(id(a), np.zeros(a.shape, np.uint8))
            c[tuple(slice(o, o + n) for o, n in zip(row["origin"], row["shape"], strict=True))] += 1
        got = [(c["name"], json.loads(c["parameters"]), set(json.loads(c["places"] or "{}")),
                set(json.loads(c["unit_parameters"] or "{}"))) for c in row["codecs"]]
        assert got == codecs(stored, a, u.chain, u.skips), (row["path"], row["coords"])
        assert row["nbytes"] == sum(x["length"] for x in row["parts"])
        if (d := row["decoded_from"]) is not None:
            assert all(x["object"] is None and x["data"] is None for x in row["parts"])
            stream = decoded(p, d)
            assert d["size"] is None or len(stream) == d["size"]
            assert all(x["start"] + x["length"] <= len(stream) for x in row["parts"])
            continue
        want = b"".join(held(p, r) for r in p.unit(u).parts)
        got_bytes = b"".join(x["data"] if x["data"] is not None else
                             p.bytes((p.object_source(x["object"]), x["start"], x["length"])) for x in row["parts"])
        assert got_bytes == want, (row["path"], row["coords"])
    for a in stored.arrays:  # every element in one unit at most, and, but where the grid is sparse, in one
        if (c := cover.get(id(a))) is not None:
            assert c.max() <= 1, a.path
            assert (a.grid is not None and a.grid.sparse is not None) or c.min() == 1, a.path
    return len(rows)


@pytest.mark.parametrize("fmt", paths.names())
def test_manifest_rows_are_the_chunk_maps_units(fmt):
    rows = 0
    for f in fixtures(fmt):
        try:
            parsed = read(f, scope=None if f.is_dir() else str(f.parent))
        except Rejected:  # inputs refkv refuses, which their own tests check
            continue
        with parsed as p:
            rows += check(p)
    if not rows:
        pytest.skip(f"no {fmt} fixture under {LARGEST} bytes that refkv reads has a unit")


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


def test_a_value_many_rows_share_is_held_once(tmp_path):
    blob, chunks = "x" * 100_000, 200
    (tmp_path / ".zgroup").write_text(json.dumps({"zarr_format": 2}))
    (tmp_path / "a").mkdir()
    (tmp_path / "a" / ".zarray").write_text(json.dumps({
        "zarr_format": 2, "shape": [chunks], "chunks": [1], "dtype": "|u1", "compressor": None,
        "filters": [{"id": "unlisted", "blob": blob}], "fill_value": 0, "order": "C"}))
    for k in range(chunks):
        (tmp_path / "a" / str(k)).write_bytes(b"\x01")
    with read(tmp_path) as p:
        table = pa.table(p.manifest())
    parameters = table.column("codecs").combine_chunks().flatten().field("parameters")
    assert len(parameters) == chunks
    assert all(blob in v.as_py() for v in parameters)
    data = {b.address: b.size for b in parameters.buffers()[2:] if b is not None}
    assert sum(data.values()) < 2 * len(blob)


def test_manifest_refuses_more_entries_than_its_budget(tmp_path):
    # 2500 units each of a chain of 2000 codecs: 5 million entries, past 2^22 and four for each of the
    # input's bytes
    filters, chunks = 2000, 2500
    (tmp_path / ".zgroup").write_text(json.dumps({"zarr_format": 2}))
    (tmp_path / "a").mkdir()
    (tmp_path / "a" / ".zarray").write_text(json.dumps({
        "zarr_format": 2, "shape": [chunks], "chunks": [1], "dtype": "|u1", "compressor": None,
        "filters": [{"id": "unlisted", "k": k} for k in range(filters)], "fill_value": 0, "order": "C"}))
    for k in range(chunks):
        (tmp_path / "a" / str(k)).write_bytes(b"\x01")
    with read(tmp_path) as p, pytest.raises(Rejected, match="budget"):
        p.manifest()


def test_object_source_refuses_a_key_the_run_did_not_list():
    with read(paths.of("npy").fixtures / "npy_c_float64.npy") as p, pytest.raises(ValueError, match="not among"):
        p.object_source("elsewhere")


def test_object_source_refuses_no_key_in_a_store():
    with read(paths.of("zarr2").fixtures / "zarr2_codecs") as p, pytest.raises(ValueError, match="names no object"):
        p.object_source(None)
