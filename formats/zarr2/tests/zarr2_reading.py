"""zarr-python's own Zarr v2 reading of a Zarr v2 store against the core's Zarr v3 hierarchy of it,
the oracle of the Zarr v2 tests (test_zarr2.py) and of the OME-Zarr tests, whose stores are Zarr v2
stores (formats/ome-zarr/tests/test_ome_zarr_models.py, which puts this directory on sys.path)."""

import json
import shutil
from pathlib import Path

import numpy as np
import zarr
from zarr.storage import LocalStore

import refkv.zarr
from refkv._narrow import ndarray

# The members numcodecs takes of each compressor: it takes no other, which the archive keeps as
# source metadata (formats/zarr2/spec.md §4
# <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#4-source-metadata>) and which
# does not change how chunks decode.
NUMCODECS = {"blosc": {"id", "cname", "clevel", "shuffle", "blocksize"}, "zlib": {"id", "level"},
             "gzip": {"id", "level"}, "zstd": {"id", "level", "checksum"}, "lz4": {"id", "acceleration"},
             "bz2": {"id", "level"}, "lzma": {"id", "format", "check", "preset", "filters"}}
# What zarr-python's Zarr v2 reader does not read: a complex fill of one number, which zarr-python 2
# read (the array has no chunks), and a nested structure, whose one chunk's bytes are read instead
NOT_READ = "complex_number_fill"
NESTED = {"struct_nested": np.dtype([("p", [("x", ">i2")]), ("q", "u1")])}


def reference_copy(store_dir: Path, tmp_path: Path) -> Path:
    """A copy of the store that zarr-python's Zarr v2 reader reads as the core does: without its
    empty objects, which have no entry (spec/zarrify.md §1.4
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>) and which
    zarr-python fails on, and with each compressor's members those numcodecs takes."""
    copy = tmp_path / f"{store_dir.name}.reference"
    shutil.copytree(store_dir, copy)
    for f in copy.rglob("*"):
        if f.is_file() and f.stat().st_size == 0:
            f.unlink()
    for f in copy.rglob(".zarray"):
        try:
            z = json.loads(f.read_text())
        except json.JSONDecodeError:  # an array that is left out
            continue
        c = z.get("compressor")
        if isinstance(c, dict) and c.get("id") in NUMCODECS:
            z["compressor"] = {k: v for k, v in c.items() if k in NUMCODECS[c["id"]]}
            f.write_text(json.dumps(z))
    return copy


def arrays_of(out) -> list[str]:
    """The paths of the output's arrays, outside `refkv_source`."""
    return sorted(k.removesuffix("zarr.json").rstrip("/") for k, v in out.bytes_entries.items()
                  if k.endswith("zarr.json") and not k.startswith("refkv_source/")
                  and json.loads(v).get("node_type") == "array")


def zarr_v2_problems(out, store_dir: Path, tmp_path: Path) -> list[str]:
    """[] when every array of `out`, the output of the store at `store_dir` zarrified from that
    directory, read through the core's Zarr v3 hierarchy and zarr-python's codecs, is the array
    zarr-python's own Zarr v2 reader (`zarr_format=2`, which reads `.zarray` itself and decodes
    chunks with numcodecs) reads of the store's `reference_copy`: of the same data type (a
    `|S<n>` or `|V<n>`'s bytes as a last axis, zarr-python's string types as Python strings),
    shape and values, with the same fill value; else what differs."""
    copy = reference_copy(store_dir, tmp_path)
    store = refkv.zarr.store(out.to_store())
    problems = []
    for path in arrays_of(out):
        if path == NOT_READ:
            continue
        got_arr = zarr.open_array(store, path=path, mode="r", zarr_format=3)
        got = ndarray(got_arr[...])
        if path in NESTED:
            want = np.frombuffer((copy / path / "0").read_bytes(), dtype=NESTED[path])
            wf = None
        else:
            want_arr = zarr.open_array(LocalStore(copy, read_only=True), path=path, mode="r", zarr_format=2)
            want, wf = ndarray(want_arr[...]), want_arr.metadata.fill_value
        kind = want.dtype.kind  # before a |S<n> or |V<n>'s bytes are made a last axis
        if kind in "SV" and not want.dtype.names:  # its bytes, as a last axis
            want = np.frombuffer(want.tobytes(), "u1").reshape(got.shape)
        if got.dtype.kind in "TO":  # zarr-python's own string types
            got, want = got.astype(object), want.astype(object)
        if not (got.dtype == want.dtype.newbyteorder("=") and got.shape == want.shape
                and np.array_equal(got, want, equal_nan=got.dtype.kind in "fcmM")):
            problems.append(f"{path}: {got.dtype}{got.shape} differs from Zarr v2's {want.dtype}{want.shape}")
        fv = got_arr.metadata.fill_value
        if got.dtype.kind in "fc":
            agree = wf is None or fv == wf or (np.isnan(ndarray(fv)) and np.isnan(wf))
        elif kind in "SVTOmM":  # a last axis's byte, or a fill that zarr-python 2 did not use
            agree = True
        else:
            agree = wf is None or fv == wf
        if not agree:
            problems.append(f"{path}: fill value {fv} != {wf}")
    return problems
