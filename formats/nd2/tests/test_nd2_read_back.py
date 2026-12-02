"""The ND2 fixtures zarrified and read back through zarr-python: every frame's chunk against the
samples formats/nd2/generators/write_fixtures.py wrote (`<name>.npz`), and the root's decoded
chunks (formats/nd2/spec.md §5.1
<https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>) against the nd2
library's decoding of them."""

import math
import re
from typing import Any

import nd2
import numpy as np
import paths
import pytest
from ir_helpers import zarrified
from test_nd2_stored import modern

from refkv._narrow import at, ndarray, sequence, string

FILES = sorted(p for p in paths.of("nd2").fixtures.glob("*.nd2") if "reject" not in p.name)
# the most chunks of a series' grid read one by one; of a larger grid, the chunks with data and the first ones
EVERY = 100_000


@pytest.mark.parametrize("path", FILES, ids=lambda p: p.name)
def test_every_frame_reads_as_the_generator_wrote_it(path, tmp_path):
    """formats/nd2/spec.md §4 <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#4-the-image>:
    each chunk of each series' full-resolution array, read through zarr-python, is the frame the
    generator wrote, of its data type, and a chunk of no frame (a frame missing from the file)
    reads as the fill value."""
    _, root, _ = zarrified(path, tmp_path, "nd2")
    wrote = {k.replace("|", "/"): v for k, v in np.load(path.with_suffix(".npz")).items()}
    for series in (string(s) for s in sequence(at(root["OME"].attrs, "ome", "series"))):
        array = root.get_array(f"{series}/0")
        grid = [math.ceil(s / c) for s, c in zip(array.shape, array.chunks, strict=True)]
        count = math.prod(grid)
        first = zip(*np.unravel_index(np.arange(min(count, 10 if count > EVERY else count)), grid), strict=True)
        indices = sorted({tuple(map(int, i)) for i in first} | (set() if count <= EVERY else {
            tuple(map(int, k.split("/")[3:])) for k in wrote if k.startswith(f"{series}/")}))
        # the axes of one sample a chunk before the frame's own
        ones = tuple(d for d, c in enumerate(array.chunks) if c == 1 and d < array.ndim - 2)
        for index in indices:
            key = f"{series}/0/c/" + "/".join(map(str, index))
            chunk = tuple(slice(i * c, (i + 1) * c) for i, c in zip(index, array.chunks, strict=True))
            got = np.squeeze(ndarray(array[chunk]), axis=ones)
            want = wrote.get(key)
            if want is None:
                assert not got.any(), key
            else:
                assert got.dtype == want.dtype, key
                np.testing.assert_array_equal(got, want, err_msg=key)


def nd2_value(v: Any) -> Any:
    """The nd2 library's decoding of an LV value as formats/nd2/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#5-source-metadata> writes it: an
    object of members `i0000000000`, ... a list, bytes a list of numbers, a non-finite float its name."""
    if isinstance(v, dict):
        if v and all(re.fullmatch(r"i[0-9]{10}", k) for k in v):
            return [nd2_value(x) for x in v.values()]
        return {k: nd2_value(x) for k, x in v.items()}
    if isinstance(v, (bytes, bytearray)):
        return list(v)
    if isinstance(v, (list, tuple)):
        return [nd2_value(x) for x in v]
    if isinstance(v, float) and not math.isfinite(v):
        return "NaN" if math.isnan(v) else "Infinity" if v > 0 else "-Infinity"
    return v


def as_nd2_reads(v: Any) -> Any:
    """The root's JSON of a decoded chunk as the nd2 library reads it: pairs an object (each name's
    first position, its last value), or a list when their names are empty; a float tag its value,
    `-0` as -0.0."""
    if isinstance(v, dict) and len(v) == 1 and next(iter(v)) == "float":
        return -0.0 if v["float"] == "-0" else v["float"]
    if isinstance(v, list) and v and all(isinstance(x, list) and len(x) == 2 and isinstance(x[0], str) for x in v):
        if all(n == "" for n, _ in v):
            return [as_nd2_reads(x) for _, x in v]
        return {n: as_nd2_reads(x) for n, x in v}
    if isinstance(v, list):
        return [as_nd2_reads(x) for x in v]
    if isinstance(v, dict):
        return {k: as_nd2_reads(x) for k, x in v.items()}
    return v


@pytest.mark.parametrize("path", FILES, ids=lambda p: p.name)
def test_the_roots_decoded_chunks_are_what_nd2_decodes(path, tmp_path):
    """formats/nd2/spec.md §5.1 <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#51-decoded-chunks>:
    each LV chunk the root's source metadata decodes is the nd2 library's decoding of it, with
    the members' prefixes kept, but for a chunk nd2 does not decode (a string of unpaired
    surrogates, which the root keeps)."""
    _, root, _ = zarrified(path, tmp_path, "nd2")
    decoded = at(root.attrs, "refkv_zarrified", "nd2", "chunks")
    assert isinstance(decoded, dict)
    with nd2.ND2File(path) as f:
        reader = modern(f)
        for chunk in reader.chunkmap:
            try:
                name = chunk.decode("utf-8")
            except UnicodeDecodeError:
                name = chunk.decode("latin-1")
            if name not in decoded or not (chunk.endswith(b"LV!") or b"LV|" in chunk):
                continue
            try:
                theirs = nd2_value(reader._decode_chunk(chunk, strip_prefix=False))
            except UnicodeDecodeError:
                continue
            assert as_nd2_reads(decoded[name]) == theirs, name
