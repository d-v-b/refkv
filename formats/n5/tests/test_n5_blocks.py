"""N5 datasets read back through the archive (formats/n5/spec.md
<https://github.com/d-v-b/refkv/blob/main/formats/n5/spec.md>), against `read_n5`, a block reader
written here from the N5 specification alone (header, column-major big-endian elements, each
compression), and against zarr-n5, an independent `n5_default`, where it reads the dataset. One
test of every array of the accepted fixture stores, read through refkv.zarr and zarr-python with
refkv's `n5_default` (refkv.formats.n5.codecs); one of the varlength block the codec refuses; and
one of the store's objects kept in the archive (test_n5.py holds the hierarchy's)."""

import gzip
import json
import struct
import zlib
from collections.abc import Callable
from pathlib import Path

import numcodecs
import numpy as np
import paths
import pytest
import zarr
from ir_helpers import store_source_problems
from outputs import zarrified as zarrify  # the profile output, not the store
from zarr.storage import LocalStore
from zarr_n5 import N5WrapperStore

import refkv.zarr
from refkv._narrow import ndarray

FIXTURES = paths.of("n5").fixtures
ACCEPTED = sorted(p for p in FIXTURES.iterdir() if p.is_dir() and "reject" not in p.name)
# the store whose one block is in varlength mode, which the codec refuses
VARLENGTH = "n5_edge_varlength_block"


def decompress(body: bytes, compression: dict) -> bytes:
    t = compression["type"]
    if t == "raw":
        return body
    if t == "gzip":
        return zlib.decompress(body) if compression.get("useZlib") else gzip.decompress(body)
    if t == "zstd":
        return numcodecs.Zstd().decode(body)
    if t == "blosc":
        return numcodecs.Blosc().decode(body)
    raise ValueError(f"compression {t}")


def read_n5(attrs: dict, get: Callable[[str], bytes | None]) -> np.ndarray:
    """The dataset with attributes `attrs`, whose block at key "i/j/..." is `get(key)` (None if
    missing), indexed in N5's dimension order: each block, truncated or padded, placed into an
    array of the dataset's dimensions; missing and empty blocks read as 0."""
    dims, block = attrs["dimensions"], attrs["blockSize"]
    compression = attrs.get("compression") or {"type": attrs["compressionType"]}
    dtype = np.dtype(attrs["dataType"]).newbyteorder(">")
    out = np.zeros(dims, dtype=dtype.newbyteorder("="))
    for idx in np.ndindex(*[-(-d // b) for d, b in zip(dims, block, strict=True)]):
        raw = get("/".join(map(str, idx)))
        if not raw:
            continue
        mode, ndim = struct.unpack_from(">HH", raw)
        if mode != 0:
            raise ValueError(f"block {idx} has mode {mode}")
        shape = struct.unpack_from(f">{ndim}I", raw, 4)
        body = decompress(raw[4 + 4 * ndim :], compression)
        n = int(np.prod(shape))
        # Column-major: the first dimension varies fastest.
        values = np.frombuffer(body, dtype=dtype, count=n).reshape(shape[::-1]).T
        dest = tuple(slice(i * b, min((i + 1) * b, d)) for i, b, d in zip(idx, block, dims, strict=True))
        take = tuple(slice(0, min(s.stop - s.start, m)) for s, m in zip(dest, shape, strict=True))
        dest = tuple(slice(s.start, s.start + t.stop) for s, t in zip(dest, take, strict=True))
        out[dest] = values[take]
    return out


def zarr_n5_read(store_dir: Path, path: str) -> np.ndarray | None:
    """The dataset as zarr-n5 reads it, or None where it cannot (a legacy `compressionType`, ...)."""
    with zarr.config.set({"codecs.n5_default": "zarr_n5.codec.default.N5DefaultCodec"}):
        try:
            a = zarr.open_array(N5WrapperStore(LocalStore(store_dir, read_only=True)), path=path, mode="r",
                                zarr_format=3)
            return ndarray(a[...])
        except Exception:  # noqa: BLE001 (any refusal of zarr-n5's: the comparison is then not made)
            return None


def arrays_of(out) -> list[str]:
    """The paths of the output's arrays, outside `refkv_source`."""
    return sorted(k.removesuffix("zarr.json").rstrip("/") for k, v in out.bytes_entries.items()
                  if k.endswith("zarr.json") and not k.startswith("refkv_source/")
                  and json.loads(v).get("node_type") == "array")


@pytest.mark.parametrize("store", [p for p in ACCEPTED if p.name != VARLENGTH], ids=lambda p: p.name)
def test_every_array_reads_as_the_n5_specification_reads_it(store):
    """Each array of every accepted store has the data type, shape and values `read_n5` reads of its
    dataset's blocks, which zarr-n5 reads too wherever it reads the dataset."""
    _, out = zarrify(str(store))
    assert out.store
    hierarchy = refkv.zarr.store(out.to_store())
    for path in arrays_of(out):
        got = ndarray(zarr.open_array(hierarchy, path=path, mode="r", zarr_format=3)[...])
        attrs = json.loads((store / path / "attributes.json").read_text())

        def get(key: str, base: Path = store / path) -> bytes | None:
            f = base / key
            return f.read_bytes() if f.is_file() else None

        want = read_n5(attrs, get)
        assert got.dtype == want.dtype, path
        assert got.shape == want.shape, path
        assert np.array_equal(got, want, equal_nan=True), path
        other = zarr_n5_read(store, path)
        assert other is None or np.array_equal(other, want, equal_nan=True), f"{path}: zarr-n5"


def test_a_varlength_block_is_not_read():
    """A block not in default mode fails its chunk's read: the `n5_default` codec refuses it
    (formats/n5/spec.md §3.1
    <https://github.com/d-v-b/refkv/blob/main/formats/n5/spec.md#31-chunks>)."""
    _, out = zarrify(str(FIXTURES / VARLENGTH))
    hierarchy = refkv.zarr.store(out.to_store())
    (path,) = arrays_of(out)
    with pytest.raises(Exception):  # noqa: B017, PT011 (the read must fail, by any error)
        zarr.open_array(hierarchy, path=path, mode="r", zarr_format=3)[...]


@pytest.mark.parametrize("store", ACCEPTED, ids=lambda p: p.name)
def test_every_object_of_the_store_is_kept(store, tmp_path):
    """The archive of every accepted store references each object whole, keeps each other object
    byte for byte under refkv_source/objects/, where no Zarr node opens, and lists exactly the
    empty objects and no ignored key (formats/n5/spec.md §6
    <https://github.com/d-v-b/refkv/blob/main/formats/n5/spec.md#6-other-objects>)."""
    _, out = zarrify(str(store))
    assert out.store
    assert store_source_problems(out, store, tmp_path) == []
