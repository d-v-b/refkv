"""Zarr v3 sharded arrays' stored arrays (formats/zarr3/stored-arrays.md), listed and zipped,
against zarr-python, which writes them: where every shard's index reads, an array's units are its
inner chunks, each a range of its shard, and its chain the inner codecs; it reads back, through
`stored_array`, as zarr-python reads the store. Where a shard's index does not read, or the codecs
are not those the profile reads inner chunks of, the units are the shards, as `sharding_indexed`
gives them."""

import base64
import warnings
from pathlib import Path
from typing import Any

import numpy as np
import pytest
import zarr
import zarr.storage
from zarr.codecs import BytesCodec, GzipCodec, ShardingCodec, TransposeCodec, ZstdCodec

import refkv.zarr
import refkv.zarrify
from refkv.build import Written, read, seal, stored_array
from refkv.errors import BudgetExceeded
from refkv.ir.stored import Each
from refkv.ir.stored import Value as ParamValue
from refkv.layouts import dump


def case(shape, shards, chunks, dtype, inner, **options) -> dict[str, Any]:
    """A sharded array: its shape, shard shape, inner chunk shape, data type and inner codecs, and
    the sharding codec's other options (or `sparse`, for values that leave inner chunks empty)."""
    return {"shape": shape, "shards": shards, "chunks": chunks, "dtype": dtype, "inner": inner, **options}


CASES: dict[str, dict[str, Any]] = {
    "regular": case((8, 4), (4, 4), (2, 2), "uint16", [BytesCodec(), ZstdCodec()]),
    "edge shards": case((7, 5), (4, 4), (2, 2), "uint16", [BytesCodec()]),
    "index at the start, big-endian, no checksum": case(
        (6, 6), (6, 3), (2, 3), "int32", [BytesCodec(endian="big")],
        index_codecs=[BytesCodec(endian="big")], index_location="start"),
    "inner transpose": case((6, 4), (6, 4), (3, 2), "int32", [TransposeCodec(order=(1, 0)), BytesCodec()]),
    "3 axes, empty inner chunks": case((4, 6, 5), (2, 6, 4), (1, 3, 2), "float32", [BytesCodec(), GzipCodec()],
                                       sparse=True),
    "one inner chunk a shard": case((5,), (2,), (2,), "uint8", [BytesCodec()]),
}


def values(shape: tuple[int, ...], dtype: str, sparse: bool) -> np.ndarray:
    """The array's values: counting up from 1, or, `sparse`, with every other slab along the first
    axis left at the fill value 0."""
    v = (np.arange(int(np.prod(shape))) + 1).reshape(shape).astype(dtype)
    if sparse:
        v[::2] = 0
    return v


def write(path: Path, zipped: bool, *, shape, shards, chunks, dtype, inner, sparse=False, **sharding) -> np.ndarray:
    """A store at `path` of one sharded root array, as zarr-python writes it; its values."""
    store = zarr.storage.ZipStore(path, mode="w") if zipped else zarr.storage.LocalStore(path)
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        a = zarr.create_array(store, shape=shape, chunks=shards, dtype=dtype, fill_value=0, compressors=None,
                              serializer=ShardingCodec(chunk_shape=chunks, codecs=inner, **sharding))
        v = values(shape, dtype, sparse)
        a[...] = v
    store.close()
    return v


def filled_chunks(v: np.ndarray, chunks: tuple[int, ...]) -> int:
    """The inner chunks of `v` not all of the fill value 0, which zarr-python stores."""
    counts = [-(-n // c) for n, c in zip(v.shape, chunks, strict=True)]
    return sum(bool(v[tuple(slice(i * c, (i + 1) * c) for i, c in zip(at, chunks, strict=True))].any())
               for at in np.ndindex(*counts))


def source_ids(parsed: Any, k: int) -> list[Any]:
    stored = parsed.ir.stored_arrays()
    a = stored.arrays[k]
    return [c.parameters.get("id") for c in (stored.chains[a.chains[0]] if a.chains else ())]


@pytest.mark.parametrize("zipped", [False, True], ids=["listed", "zipped"])
@pytest.mark.parametrize("case", CASES)
def test_a_sharded_arrays_units_are_its_inner_chunks(tmp_path, case, zipped):
    c = CASES[case]
    path = tmp_path / ("s.zip" if zipped else "s")
    v = write(path, zipped, **c)
    inner = [x for x in c["inner"] if isinstance(x, TransposeCodec)]
    order = tuple(inner[0].order) if inner else None
    with read(path) as parsed:
        (a,) = parsed.ir.stored_arrays().arrays
        assert ParamValue("sharding_indexed") not in source_ids(parsed, 0)
        assert a.axes == order
        storage = [c["chunks"][i] for i in order] if order else list(c["chunks"])
        assert a.grid is not None
        assert a.grid.axes == tuple(Each(n) for n in storage)
        assert len(parsed.ir.units(0)) == filled_chunks(v, c["chunks"])
        n = np.dtype(c["dtype"]).itemsize
        raw = {"name": "raw_bytes", "configuration": {"length_bytes": n}}
        array = stored_array(parsed, 0, raw, fill_value=base64.b64encode(bytes(n)).decode())
        out = Written({"zarr.json": dump({"zarr_format": 3, "node_type": "group", "attributes": {}})})
        ours = refkv.zarr.store(seal(out | array.entries(to="a"), [parsed]))
        got = np.asarray(zarr.open_array(ours, path="a", mode="r")[...])
    big = any(isinstance(x, BytesCodec) and getattr(x.endian, "value", x.endian) == "big" for x in c["inner"])
    assert got.tobytes() == v.astype(v.dtype.newbyteorder(">" if big else "<")).tobytes()


def corrupt_index(path: Path) -> None:
    """Flips a bit of the first shard's index, so its checksum fails."""
    shard = path / "c" / "0" / "0"
    b = bytearray(shard.read_bytes())
    b[-5] ^= 1
    shard.write_bytes(bytes(b))


def truncate(path: Path) -> None:
    """Cuts the first shard to fewer bytes than its index."""
    shard = path / "c" / "0" / "0"
    shard.write_bytes(shard.read_bytes()[:8])


FALLBACKS: dict[str, tuple[dict[str, Any], Any]] = {
    "a codec over the whole shard": ({"compressors": [ZstdCodec()]}, None),
    "a transpose before the sharding codec": ({"filters": [TransposeCodec(order=(1, 0))]}, None),
    "a shard whose index fails its checksum": ({}, corrupt_index),
    "a shard shorter than its index": ({}, truncate),
}


@pytest.mark.parametrize("case", FALLBACKS)
def test_a_sharded_arrays_units_are_its_shards_where_its_inner_chunks_do_not_read(tmp_path, case):
    options, damage = FALLBACKS[case]
    codecs: dict[str, Any] = {"compressors": None, **options}
    path = tmp_path / "s"
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        a = zarr.create_array(zarr.storage.LocalStore(path), shape=(4, 4), chunks=(4, 2), dtype="uint8", fill_value=0,
                              serializer=ShardingCodec(chunk_shape=(2, 2), codecs=[BytesCodec()]),
                              **codecs)
        a[...] = np.arange(1, 17, dtype="uint8").reshape(4, 4)
    if damage is not None:
        damage(path)
    shards = sum(1 for f in (path / "c").rglob("*") if f.is_file() and f.stat().st_size)
    with read(path) as parsed:
        assert len(parsed.ir.stored_arrays().arrays) == 1
        assert source_ids(parsed, 0)[0] == ParamValue("sharding_indexed")
        assert len(parsed.ir.units(0)) == shards == 2
        assert all(u.ranges is not None and u.ranges[0][1] == 0 for u in parsed.ir.units(0))


@pytest.mark.parametrize("zipped", [False, True], ids=["listed", "zipped"])
def test_zarrify_reads_no_shard_index(tmp_path, zipped):
    """`zarrify` asks for no stored arrays in full: its output does not depend on a shard's bytes,
    so it reads none, where `read` reads each shard's index."""
    path = tmp_path / ("s.zip" if zipped else "s")
    write(path, zipped, **CASES["regular"])
    info: Any = refkv.zarrify.zarrify(str(path)).info
    with read(path) as parsed:
        (a,) = parsed.ir.stored_arrays().arrays
        assert a.grid is not None
        assert a.grid.axes == (Each(2), Each(2))
    if zipped:
        # the tail, the central directory, the local headers and the documents: no round of indexes
        assert info["planner"]["batches"] == 4
    else:
        # the root's zarr.json alone, where `read` also reads the two shards' indexes
        assert info["reads"]["objects"] == 1


@pytest.mark.parametrize("zipped", [False, True], ids=["listed", "zipped"])
def test_shard_indexes_past_their_budget_refuse_and_raised_read(tmp_path, zipped):
    """formats/zarr3/stored-arrays.md: the two shards' indexes, 2 x (4 x 16 + 4) bytes, pass a
    `zarr3.max_shard_indexes` of 135, refusing the store, naming it; at 136 the units are the inner
    chunks, as at the defaults. `zarrify`, which reads no index, is not refused."""
    path = tmp_path / ("s.zip" if zipped else "s")
    write(path, zipped, **CASES["regular"])
    with pytest.raises(BudgetExceeded) as e, read(path, limits={"zarr3.max_shard_indexes": 135}):
        pass
    assert e.value.limit == "zarr3.max_shard_indexes"
    assert "135" in str(e.value)
    with read(path, limits={"zarr3.max_shard_indexes": 136}) as parsed:
        assert len(parsed.ir.units(0)) == 8
    refkv.zarrify.zarrify(str(path), limits={"zarr3.max_shard_indexes": 1})
