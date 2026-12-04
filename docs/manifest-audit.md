# Auditing inputs with DuckDB and polars

`refkv.build` reads an input and gives its manifest
([spec/stored-array.md §4.3](../spec/stored-array.md#43-the-manifest)): an Arrow table with one row
for each chunk of every array the input stores. A row says where the chunk lies in its array, which
codecs decode it, and where its bytes are, as ranges of the objects the input is made of. No Zarr
and no other output is involved, so the manifest answers questions about the inputs themselves:
how each array is chunked and compressed, how many bytes a reader of every chunk fetches, and from
which files. This example audits a few inputs with DuckDB and polars, then reads every chunk as its
row says.

## The manifest

`p.manifest()` returns an object that pyarrow (`pa.table`), polars (`pl.DataFrame`, or
`pl.from_arrow` of a pyarrow table) and DuckDB read. Its columns, as the example uses them:

- **`path`**: where in the input the array is described: the header of an `.npy` file, a member's
  header in an `.npz` archive, a Zarr array's `.zarray`. A row also gives the array's index,
  `array_index`, for a format that numbers its arrays.
- **`coords`, `origin`, `shape`**: the chunk's coordinates in its array's grid, its first element and
  its shape, cut at the array's edge; **`unit_shape`** is the chunk's whole shape, which the stored
  bytes decode to.
- **`codecs`**: the codecs that decode the chunk, in order, as JSON text: each one's `name`,
  `parameters` and `places`. DuckDB reads it with its JSON functions, polars with
  `str.json_decode`. A chunk of a format that codes chunks of one array differently (an HDF5 chunk
  that skips a filter) lists its own.
- **`item_bits`, `pad_from`**: the size of an element in bits, and how elements that are not whole
  bytes pack, so a decoded chunk's size is known.
- **`parts`**: the chunk's bytes, in order: each a range (`object`, `start`, `length`) of an object
  named by its key, or bytes the manifest holds itself (`data`, such as a JPEG's tables). A key
  is none for the input file itself; `p.object_source(key)` gives its index in `p.sources`, whose
  `url` locates it.
- **`decoded_from`**: for a chunk in a stream that is decoded first (a deflated `.npz` member, a
  gzipped FITS file), the stream: its `object`, `start` and `length`, its `transform`, and its decoded
  `size`. The chunk's `parts` are then ranges of what the stream decodes to.
- **`nbytes`**: the stored bytes' total.

A value many rows share, such as an array's path or its codecs' text, is held once, so the table
stays small for inputs with many chunks. Copying a column out row by row (`to_pylist`) copies each
row's value.

## The example

Without arguments, the example writes three inputs to `./manifest_audit/`: an `.npy` file, a
compressed `.npz` archive, and a Zarr v2 store with zlib-compressed chunks. With paths, it audits
those inputs instead: any file or store refkv reads. It prints how each array is stored (DuckDB, over
all the manifests as one table) and what reading every chunk fetches from each object (polars). It
then reads every chunk as its row says, decodes those whose codecs it has (zlib, gzip, and the
deflate, gunzip and bunzip2 streams), and lists any chunk that does not decode, or decodes to a size
not its chunk's. The file is [examples/manifest_audit.py](examples/manifest_audit.py). uv builds
refkv from GitHub, which needs a Rust toolchain, until a release on PyPI has `manifest`; refkv 0.2.0
does not:

<!-- include: examples/manifest_audit.py -->
```python
# /// script
# requires-python = ">=3.12"
# dependencies = ["refkv", "numpy", "pyarrow", "polars", "duckdb"]
#
# [tool.uv.sources]
# refkv = { git = "https://github.com/d-v-b/refkv", subdirectory = "python" }
# ///
"""What a few inputs store, and where each chunk's bytes are, audited with DuckDB and polars.

refkv reads each input and gives its manifest: an Arrow table with one row per chunk of every
array the input stores, with the chunk's place in its array, the codecs that decode it, and its
bytes as ranges of objects named by key (none: the input file itself). The manifests of all the
inputs are one table, which DuckDB and polars query as it is. refkv makes no output.

Run with `uv run docs/examples/manifest_audit.py [PATH ...]`. Without PATHs, it first writes
three inputs to ./manifest_audit/: a NumPy .npy file, a compressed .npz archive (each member
deflated, so its chunk is a range of what the member decodes to) and a Zarr v2 store with
zlib-compressed chunks. It prints how each array is stored and what reading every chunk fetches
from each object, then reads every chunk as its row says, decodes those whose codecs it has, and
lists any that do not decode, or decode to a size not their chunk's.
"""

import bz2
import gzip
import json
import math
import sys
import zlib
from pathlib import Path

import duckdb
import numpy as np
import polars as pl
import pyarrow as pa

from refkv.build import Parsed, read

# the codecs, and the transforms of the streams a chunk is decoded from, this example decodes
DECODERS = {"zlib": zlib.decompress, "gzip": gzip.decompress}
TRANSFORMS = {"deflate": lambda raw: zlib.decompressobj(-15).decompress(raw), "gunzip": gzip.decompress,
              "bunzip2": bz2.decompress}


def write_inputs(root: Path) -> list[Path]:
    """Three small inputs under `root`: an .npy file, a compressed .npz archive and a Zarr v2 store."""
    root.mkdir(exist_ok=True)
    np.save(root / "image.npy", np.arange(10_000, dtype="<f8").reshape(100, 100))
    np.savez_compressed(root / "pair.npz", counts=np.arange(50, dtype="<i4"), mask=np.ones((3, 4), ">u2"))
    store = root / "tiles.zarr"
    (store / "t").mkdir(parents=True, exist_ok=True)
    (store / ".zgroup").write_text(json.dumps({"zarr_format": 2}))
    (store / "t" / ".zarray").write_text(json.dumps({
        "zarr_format": 2, "shape": [100, 100], "chunks": [64, 64], "dtype": "<u2", "fill_value": 0,
        "order": "C", "compressor": {"id": "zlib", "level": 1}, "filters": None}))
    values = np.arange(10_000, dtype="<u2").reshape(100, 100)
    for i in range(2):
        for j in range(2):
            chunk = np.zeros((64, 64), "<u2")  # a Zarr v2 edge chunk is stored whole
            part = values[64 * i:64 * (i + 1), 64 * j:64 * (j + 1)]
            chunk[:part.shape[0], :part.shape[1]] = part
            (store / "t" / f"{i}.{j}").write_bytes(zlib.compress(chunk.tobytes()))
    return [root / "image.npy", root / "pair.npz", store]


def fetches(chunks: pl.DataFrame) -> pl.DataFrame:
    """What reading every chunk fetches, as (object, start, length): a range for each part the
    manifest does not hold itself, and each stream a chunk is decoded from, once (that chunk's
    parts are ranges of what the stream decodes to, not of an object)."""
    ranges = (chunks.filter(pl.col("decoded_from").is_null()).explode("parts").unnest("parts")
              .filter(pl.col("data").is_null()).select("object", "start", "length"))
    streams = (chunks.filter(pl.col("decoded_from").is_not_null()).unnest("decoded_from")
               .select("object", "start", "length").unique())
    return pl.concat([ranges, streams])


def stored(p: Parsed, row: dict) -> bytes | None:
    """A chunk's stored bytes, read as its manifest row says; None in a stream this example cannot decode."""

    def bytes_of(key: str | None, start: int, length: int) -> bytes:
        return p.bytes((p.object_source(key), start, length))

    if (stream := row["decoded_from"]) is not None:
        if (transform := TRANSFORMS.get(stream["transform"])) is None:
            return None
        decoded = transform(bytes_of(stream["object"], stream["start"], stream["length"])[stream["skip"] or 0:])
        return b"".join(decoded[x["start"]:x["start"] + x["length"]] for x in row["parts"])
    # a part is a range of an object, or bytes the manifest holds itself (`data`, such as a JPEG's tables)
    return b"".join(x["data"] if x["data"] is not None else bytes_of(x["object"], x["start"], x["length"])
                    for x in row["parts"])


def decode(row: dict, data: bytes | None) -> bytes | None:
    """A chunk's stored bytes decoded by its codecs, in order; None for a codec this example lacks."""
    if data is None:
        return None
    for codec in json.loads(row["codecs"]):
        if codec["name"] not in DECODERS:
            return None
        data = DECODERS[codec["name"]](data)
    return data


def size(row: dict) -> int | None:
    """A decoded chunk's size: its whole chunk's elements, of `item_bits` bits each, packed
    unbroken from axis `pad_from` on, each run over that axis and those after it ending on a byte;
    None where the manifest gives no element size."""
    if (bits := row["item_bits"]) is None:
        return None
    axis = row["pad_from"] or 0
    return math.prod(row["unit_shape"][:axis]) * -(-math.prod(row["unit_shape"][axis:]) * bits // 8)


def audit(path: Path) -> tuple[pa.Table, pl.DataFrame, list[str]]:
    """The input at `path`'s manifest and fetches, each with a column `file` naming it, the
    fetches with the URL of their object; and its chunks that do not decode, or decode to a size
    not their chunk's."""
    with read(path) as p:
        chunks = pa.table(p.manifest())
        reads = fetches(pl.from_arrow(chunks))
        keys = reads.get_column("object").unique().to_list()
        urls = pl.DataFrame({"object": keys, "url": [p.sources[p.object_source(key)].url for key in keys]},
                            schema={"object": pl.String, "url": pl.String})
        reads = reads.join(urls, on="object", nulls_equal=True)
        wrong = []
        for row in chunks.to_pylist():
            at = f"{path} {row['path']} chunk {row['coords']}"
            try:
                data = decode(row, stored(p, row))
            except (zlib.error, OSError, EOFError) as e:  # what zlib, gzip and bz2 raise for bytes not theirs
                wrong.append(f"{at} does not decode: {e}")
                continue
            if data is not None and (want := size(row)) is not None and len(data) != want:
                wrong.append(f"{at} decodes to {len(data)} bytes, not {want}")
    name = pa.array([str(path)] * chunks.num_rows, pa.string())
    return chunks.append_column("file", name), reads.with_columns(file=pl.lit(str(path))), wrong


def main(paths: list[Path]) -> None:
    audits = [audit(path) for path in paths]
    chunks = pa.concat_tables(a[0] for a in audits)

    # how each array is stored: its chunks by their codecs (a format may code chunks of one array
    # differently) and the stream they are in, and their stored bytes against the array's
    print(duckdb.sql("""
        select file, path,
               coalesce(nullif(array_to_string(json_extract_string(codecs, '$[*].name'), ' | '), ''), 'none')
                   as chain,
               decoded_from.transform as in_stream,
               count(*) as chunks,
               sum(nbytes)::ubigint as stored_bytes,
               sum(list_product(shape)::ubigint * item_bits // 8)::ubigint as array_bytes
        from chunks group by all order by all
    """))

    # what reading every chunk fetches from each object
    reads = pl.concat(a[1] for a in audits)
    print(reads.group_by("file", "url", maintain_order=True).agg(reads=pl.len(), bytes=pl.col("length").sum()))

    wrong = [w for a in audits for w in a[2]]
    print(*wrong, sep="\n")
    print(f"{chunks.num_rows} chunks read as the manifest says, {len(wrong)} not decoding to their chunk's size")


if __name__ == "__main__":
    main([Path(arg) for arg in sys.argv[1:]] or write_inputs(Path("manifest_audit")))
```
