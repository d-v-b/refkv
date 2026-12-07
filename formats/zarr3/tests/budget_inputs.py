"""Inputs of the cases of formats/zarr3/tests/budgets.json that no fixture is: each public function
writes a Zarr v3 store into the directory it is given and returns its path
(python/tests/ir/test_format_budgets.py, the inputs past a limit's default, `past`); the private
ones are their helpers."""

import json
from pathlib import Path

# the defaults of refkv's limits of a JSON document (rust/refkv-core/src/infra/json.rs) and of the
# Zarr v3 profile's limit `zarr3.max_shard_indexes` (rust/refkv-core/src/formats/zarr3/schema.json,
# `limits`) these inputs pass
JSON_BYTES = 1 << 24
JSON_DEPTH = 256
MAX_SHARD_INDEXES = 1 << 24

# the bytes of an inner chunk's entry in a shard's index: its offset and length, 8 bytes each
ENTRY = 16


def _group(directory: Path, attributes: object) -> Path:
    """A store of a root group whose attributes are `attributes`."""
    store = directory / "store"
    store.mkdir()
    (store / "zarr.json").write_text(json.dumps({"zarr_format": 3, "node_type": "group", "attributes": attributes}))
    return store


def long_document(directory: Path) -> Path:
    """A store of a root group whose zarr.json is more than `json_bytes`' default of 2^24 bytes: an
    attribute of text that long."""
    return _group(directory, {"text": "x" * JSON_BYTES})


def deep_document(directory: Path) -> Path:
    """A store of a root group whose attributes nest objects more than `json_depth`'s default of 256
    deep."""
    attributes: dict = {}
    for _ in range(JSON_DEPTH + 8):
        attributes = {"a": attributes}
    return _group(directory, attributes)


def long_shard_index(directory: Path) -> Path:
    """A store of a root array of one shard whose index lists more than 2^20 inner chunks, more than
    `zarr3.max_shard_indexes`' default of 2^24 bytes of index: each entry 2^64 - 1 twice, an inner
    chunk the shard does not hold, and the shard its index alone."""
    chunks = MAX_SHARD_INDEXES // ENTRY + 1
    store = directory / "store"
    (store / "c").mkdir(parents=True)
    sharding = {"name": "sharding_indexed", "configuration": {
        "chunk_shape": [1], "codecs": [{"name": "bytes"}],
        "index_codecs": [{"name": "bytes", "configuration": {"endian": "little"}}], "index_location": "end"}}
    (store / "zarr.json").write_text(json.dumps({
        "zarr_format": 3, "node_type": "array", "shape": [chunks], "data_type": "uint8",
        "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [chunks]}},
        "chunk_key_encoding": {"name": "default", "configuration": {"separator": "/"}},
        "fill_value": 0, "codecs": [sharding], "attributes": {}}))
    (store / "c" / "0").write_bytes(b"\xff" * (chunks * ENTRY))
    return store
