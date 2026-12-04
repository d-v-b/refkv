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
inputs are one table, which DuckDB and polars query as it is. refkv makes no output, and no chunk
is read or decoded.

Run with `uv run docs/examples/manifest_audit.py [INPUT ...]`, each INPUT a local path or a URL
refkv reads. Without INPUTs, it first writes three inputs to ./manifest_audit/: a NumPy .npy file,
a compressed .npz archive (each member deflated, so its chunk is a range of what the member
decodes to) and a Zarr v2 store with zlib-compressed chunks. It prints how each array is stored,
then what a reader of every chunk fetches from each object, against the object's size.
"""

import json
import sys
import zlib
from pathlib import Path

import duckdb
import numpy as np
import polars as pl
import pyarrow as pa

from refkv.build import read

RANGE = {"object": pl.String, "start": pl.UInt64, "length": pl.UInt64}


def write_inputs(root: Path) -> list[str]:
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
    return [str(root / "image.npy"), str(root / "pair.npz"), str(store)]


def fetches(chunks: pl.DataFrame) -> pl.DataFrame:
    """What a reader of every chunk fetches, as distinct (object, start, length) ranges: each part of
    a chunk the manifest does not hold itself (`data`), each place a codec reads a parameter from (a
    JPEG's tables, say), and, for a chunk or place in a stream that is decoded first, the stream
    instead, whose decoded bytes the chunk's parts, or the place, are ranges of."""
    parts = (chunks.filter(pl.col("decoded_from").is_null()).explode("parts").unnest("parts")
             .filter(pl.col("data").is_null()).select(*RANGE))
    streams = chunks.filter(pl.col("decoded_from").is_not_null()).unnest("decoded_from").select(*RANGE)
    # a chain's codecs are one text many chunks share: read each text once, not once for each chunk
    places = [place.get("decoded_from") or place for text in chunks.get_column("codecs").unique()
              for codec in json.loads(text) for place in codec["places"].values()]
    in_codecs = pl.DataFrame([{k: place[k] for k in RANGE} for place in places], schema=RANGE)
    return pl.concat([parts, streams, in_codecs]).unique()


def covered(ranges: pl.DataFrame) -> pl.DataFrame:
    """The bytes of each object that ranges cover, each counted once: arrays may overlap (a FITS
    table's heap, say, is an array of its own and holds its image's tiles), and so may their ranges."""
    spans = ranges.with_columns(end=pl.col("start") + pl.col("length")).sort("object", "start")
    # a span starts where a range begins past the end of every range before it in its object
    starts = pl.col("start") > pl.col("end").cum_max().shift(1).over("object")
    spans = spans.with_columns(span=starts.fill_null(value=True).cum_sum())
    spans = spans.group_by("object", "span").agg(pl.col("start").min(), pl.col("end").max())
    return spans.group_by("object").agg(covered=(pl.col("end") - pl.col("start")).sum())


def audit(location: str) -> tuple[pa.Table, pl.DataFrame]:
    """The manifest of the input at `location`, and what a reader of every chunk fetches from each of
    its objects (its key, URL and size; how many ranges, and the bytes they cover), each with a column
    `input`."""
    with read(location) as p:
        chunks = pa.table(p.manifest())
        ranges = fetches(pl.DataFrame(chunks))
        keys = ranges.get_column("object").unique().to_list()
        sources = [p.sources[p.object_source(key)] for key in keys]
        objects = pl.DataFrame({"object": keys, "url": [s.url for s in sources], "size": [s.size for s in sources]},
                               schema={"object": pl.String, "url": pl.String, "size": pl.UInt64})
    by_object = (ranges.group_by("object").agg(ranges=pl.len()).join(covered(ranges), on="object", nulls_equal=True)
                 .join(objects, on="object", nulls_equal=True).sort("url"))
    named = pa.array([location] * chunks.num_rows, pa.string())
    return chunks.append_column("input", named), by_object.with_columns(input=pl.lit(location))


def main(locations: list[str]) -> None:
    audits = [audit(location) for location in locations]
    chunks = pa.concat_tables(a[0] for a in audits)

    # how each array is stored (an array is its path and, where the path describes several, its
    # index): its chunks by their chain of codecs (in encoding order: decoding runs it last to first;
    # a format may code chunks of one array differently) and the stream they are in, and the chunks'
    # bytes where they lie (for a chunk in a stream, in what the stream decodes to)
    # (each distinct codecs text is parsed once, as many chunks share it)
    summary = duckdb.sql("""
        with chains as (
            select codecs,
                   coalesce(nullif(array_to_string(json_extract_string(codecs, '$[*].label'), ' | '), ''), 'none')
                       as chain
            from (select distinct codecs from chunks))
        select input, path, array_index, chain, decoded_from.transform as in_stream,
               count(*) as chunks, sum(nbytes)::ubigint as chunk_bytes
        from chunks join chains using (codecs) group by all order by all
    """)
    assert summary is not None  # a query, not a statement, gives a relation
    summary.show(max_width=250, max_col_width=200, max_rows=10_000)

    # what a reader of every chunk fetches from each object, against the object's size
    objects = pl.concat(a[1] for a in audits).select("input", "url", "size", "ranges", "covered")
    with pl.Config(fmt_str_lengths=200, tbl_width_chars=250, tbl_rows=-1):
        print(objects)
    print(f"{chunks.num_rows} chunks, {objects.get_column('ranges').sum()} ranges from {objects.height} objects")


if __name__ == "__main__":
    main(sys.argv[1:] or write_inputs(Path("manifest_audit")))
