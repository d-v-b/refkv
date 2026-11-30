"""Checks the browser ND2 zarrifier's output on the synthetic ND2 files.

Each fixtures/nd2/*.nd2 is served over local HTTP and zarrified by
js/conformance/zarrify.ts (the browser code, run under Node). Every chunk
of the archive is read through the reference reader and zarr-python and must
equal the pixels write_fixtures.py wrote (<name>.npz); chunks absent from the
npz (missing frames) must read as the fill value. The root's decoded chunks must be the nd2
package's decoding, and the archive must reference the whole file under refkv_source, byte for
byte. `nd2_reject_*` files must be rejected.

Usage: uv run python js/test/nd2/verify.py
"""

from __future__ import annotations

import math
import re
import sys
from pathlib import Path

import nd2 as nd2lib
import numpy as np
import zarr
from nd2._readers import ModernReader

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))
import paths

FIXTURES = paths.of("nd2").fixtures
sys.path.insert(0, str(paths.VZIP_CONFORMANCE))

import refkv.zarr  # noqa: E402  (a vzip archive as a zarr store)
from refkv._narrow import at, ndarray, sequence, string  # noqa: E402

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))  # js/test, for verify_common
from verify_common import LOOPBACK_SOURCES, metadata_v3, run, serve, source_problems  # noqa: E402


def lv_norm(v):
    """The nd2 package's decoding of an LV value, as spec/zarrify/nd2.md §5
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/nd2.md#5-source-metadata> writes it."""
    if isinstance(v, dict):
        if v and all(re.fullmatch(r"i[0-9]{10}", k) for k in v):
            return [lv_norm(x) for x in v.values()]
        return {k: lv_norm(x) for k, x in v.items()}
    if isinstance(v, (bytes, bytearray)):
        return list(v)
    if isinstance(v, (list, tuple)):
        return [lv_norm(x) for x in v]
    if isinstance(v, float) and not math.isfinite(v):
        return "NaN" if math.isnan(v) else "Infinity" if v > 0 else "-Infinity"
    return v



def ours_norm(v):
    """Our JSON (spec/zarrify/nd2.md §5.1
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/nd2.md#51-decoded-chunks>) as the nd2
    package reads it: pairs
    as an object (first position, last value), or as a list when their names are empty;
    a float tag as lv_norm writes the value (-0 as -0.0). An integer is one already, exact."""
    if isinstance(v, dict) and len(v) == 1 and next(iter(v)) == "float":
        x = v["float"]
        return -0.0 if x == "-0" else x
    if isinstance(v, list) and v and all(isinstance(x, list) and len(x) == 2 and isinstance(x[0], str) for x in v):
        if all(n == "" for n, _ in v):
            return [ours_norm(x) for _, x in v]
        out = {}
        for n, x in v:
            out[n] = ours_norm(x)
        return out
    if isinstance(v, list):
        return [ours_norm(x) for x in v]
    if isinstance(v, dict):
        return {k: ours_norm(x) for k, x in v.items()}
    return v


def read_text(b: bytes) -> str:
    try:
        return b.decode("utf-8")
    except UnicodeDecodeError:
        return b.decode("latin-1")


def modern_reader(f: nd2lib.ND2File) -> ModernReader:
    """`f`'s reader, whose chunk map, loader and decoder the checks read: the modern one (the
    fixtures are not legacy JPEG 2000 files)."""
    r = f._rdr
    if not isinstance(r, ModernReader):
        raise TypeError(f"expected a ModernReader, got {type(r).__name__}")
    return r


def decoded_chunk_problems(path: Path, root, out: Path) -> list[str]:
    """The root's decoded chunks (spec/zarrify/nd2.md §5.1
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/nd2.md#51-decoded-chunks>)
    against the nd2 package's decoder, and the whole file referenced under refkv_source, byte
    for byte (the frames' pixels are checked against the expected arrays)."""
    problems = source_problems(out, path)
    decoded = root.attrs["refkv_zarrified"]["nd2"]["chunks"]
    with nd2lib.ND2File(path) as f:
        r = modern_reader(f)
        for k in r.chunkmap:
            name = read_text(k)
            if name in decoded and (k.endswith(b"LV!") or b"LV|" in k):
                try:
                    theirs = lv_norm(r._decode_chunk(k, strip_prefix=False))
                except UnicodeDecodeError:
                    continue  # nd2 cannot decode unpaired surrogates, which ours keep
                if ours_norm(decoded[name]) != theirs:
                    problems.append(f"{name}: {str(decoded[name])[:60]} vs {str(theirs)[:60]}")
    return problems


def check(nd2: Path, out: Path, _) -> tuple[list, str]:
    """A zarrified file's problems: its chunks' metadata, then every chunk against the values the generator
    wrote; and its chunk count and axes."""
    root = zarr.open_group(refkv.zarr.open(str(out), policy=LOOPBACK_SOURCES), mode="r", zarr_format=3)
    meta = decoded_chunk_problems(nd2, root, out)
    expected = {k.replace("|", "/"): v for k, v in np.load(nd2.with_suffix(".npz")).items()}
    root = zarr.open_group(refkv.zarr.open(str(out), policy=LOOPBACK_SOURCES), mode="r", zarr_format=3)
    problems, chunks = [], 0
    series_paths = [string(x) for x in sequence(at(root["OME"].attrs, "ome", "series"))]
    for series in series_paths:
        arr = root.get_array(f"{series}/0")
        grid = [s // c for s, c in zip(arr.shape, arr.chunks, strict=True)]
        # Every chunk, or for a large grid the chunks with data and the first ones.
        indices = list(np.ndindex(*grid)) if math.prod(grid) <= 100_000 else sorted(
            {tuple(map(int, k.split("/")[3:])) for k in expected if k.startswith(f"{series}/")}
            | {i for i, _ in zip(np.ndindex(*grid), range(10), strict=False)})
        for index in indices:
            key = f"{series}/0/c/" + "/".join(map(str, index))
            sel = tuple(slice(i * c, (i + 1) * c) for i, c in zip(index, arr.chunks, strict=True))
            got = np.squeeze(ndarray(arr[sel]),
                             axis=tuple(d for d, c in enumerate(arr.chunks) if c == 1 and d < arr.ndim - 2))
            want = expected.get(key)
            chunks += 1
            if want is None:
                if np.any(got != 0):
                    problems.append(f"{key}: expected the fill value")
            elif got.dtype != want.dtype or not np.array_equal(got, want):
                problems.append(f"{key}: differs ({got.dtype} {got.shape} vs {want.dtype} {want.shape})")
    axes = metadata_v3(root.get_array(series_paths[0] + "/0")).dimension_names
    return ([f"CHUNKS: {x}" for x in meta[:3]] + problems[:3],
            f"({chunks} chunks, {len(expected)} with data, axes {axes})")


def main() -> int:
    paths = sorted(FIXTURES.glob("nd2_*.nd2"))
    return run(paths, check, url=serve(paths), width=34, failure_tail=1500)


if __name__ == "__main__":
    sys.exit(main())
