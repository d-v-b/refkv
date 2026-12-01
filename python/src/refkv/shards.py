"""Virtual shards: one reference per (array, shard) instead of one per chunk.

A zarr v3 shard is `[inner chunks...][index]`, where the index lists
(offset, nbytes) of every inner chunk relative to the start of the shard.
If every chunk in a block of the chunk grid lives in the same source file,
that block can be exposed as a shard whose value is the concatenation

    [source file bytes 0..end] ++ [index bytes (inline)]

and whose index offsets are simply the chunk offsets in the source file.
zarr's own sharding codec then does the lookup, and the reference store maps its
range requests onto the source file. The per-chunk manifest becomes a
standard zarr shard index (16 bytes per chunk).
"""

from __future__ import annotations

import itertools
import math
import operator
from collections.abc import Iterator
from pathlib import Path
from typing import TYPE_CHECKING, Literal, cast

import numpy as np

from refkv._extras import missing

if TYPE_CHECKING:
    import xarray as xr

try:
    import zarr
    from virtualizarr.manifests import ManifestArray
    from virtualizarr.writers.icechunk import update_attributes
except ImportError as e:
    raise missing("virtualizarr", "Sharded archives of VirtualiZarr datasets (refkv.shards)",
                  e) from e
from zarr.codecs import BytesCodec, ShardingCodec
from zarr.core.buffer import Buffer
from zarr.storage import MemoryStore

from refkv.convert import _write_loadable, consolidate, read_at_open
from refkv.pb import Concat, Range, Reference, Source
from refkv.policy import Policy
from refkv.refstore import ReferenceStore
from refkv.vzip.names import RESERVED_PREFIX

_MISSING = np.uint64(2**64 - 1)


def _shard_refs(ma: ManifestArray, chunks_per_shard: tuple[int, ...],
                shift: int = 0) -> Iterator[tuple[tuple[int, ...], str, int, bytes]]:
    """Yield (shard index, url, end of last chunk, shard index bytes) per non-empty shard.

    `shift` is added to every chunk offset in the index: the number of bytes that
    precede the source file in the shard value (the index size, when the index
    is at the start).
    """
    m = ma.manifest
    paths, offsets, lengths = m._paths, m._offsets, m._lengths  # noqa: SLF001 (virtualizarr's arrays)
    grid = m.shape_chunk_grid
    n_shards = [-(-g // c) for g, c in zip(grid, chunks_per_shard, strict=True)]
    for sidx in itertools.product(*map(range, n_shards)):
        block = tuple(slice(i * c, (i + 1) * c) for i, c in zip(sidx, chunks_per_shard, strict=True))
        p, o, n = paths[block], offsets[block], lengths[block]
        present = p != ""
        if not present.any():
            continue
        urls = np.unique(p[present])
        if len(urls) != 1:
            raise ValueError(f"shard {sidx} spans {len(urls)} files; choose a smaller shard")
        # pad partial edge shards to the full shard shape
        idx = np.full((*chunks_per_shard, 2), _MISSING, dtype="<u8")
        sl = tuple(slice(0, s) for s in p.shape)
        idx[(*sl, 0)] = np.where(present, o + np.uint64(shift), _MISSING)
        idx[(*sl, 1)] = np.where(present, n, _MISSING)
        end = int((o[present] + n[present]).max())
        yield sidx, str(urls[0]), end, idx.tobytes()


def write_vzip_sharded(
    vds: xr.Dataset,
    path: str | Path,
    chunks_per_shard: dict[str, tuple[int, ...]],
    *,
    inline_index: bool = False,
    page_size: int | None = None,
    index_location: Literal["start", "end"] = "end",
    policy: Policy | None = None,
) -> None:
    """Like `write_vzip`, but store each virtual variable as virtual shards; returns None.

    `chunks_per_shard` maps the name of every virtual variable of `vds` to the
    number of its chunks a shard holds along each dimension: an unlisted one
    raises KeyError. Loadable variables are written as bytes, as `write_vzip`
    writes them.

    By default each shard index is a hidden DEFLATE-compressed entry that the
    shard's reference points at through an internal source, so the central directory
    stays small and indexes load lazily. `inline_index=True` puts the index
    bytes in the reference itself (all indexes are then read on open).

    `index_location` is written to the sharding codec metadata, and the shard
    value is built to match: `[file] ++ [index]` for "end", `[index] ++ [file]`
    for "start" (with chunk offsets shifted past the index).

    The archive is a `refkv.ReferenceStore`'s, written by `ReferenceStore.save_vzip`, as every
    archive refkv writes is. `policy` is the reader policy its sources are checked against before
    anything is written (default `Policy()`, the default reader's), as `save_vzip` checks them: a
    source it refuses raises ResolutionError (a ValueError), and nothing is written. The default
    refuses, among others, an `s3://` URL, an `http(s)` URL of a loopback or private host, and a
    `file:` URL that names a host (a UNC path): see `refkv.Policy` and spec/refkv.md §6.7
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>. Pass the policy the
    archive's readers will use, such as `Policy(schemes={"s3"})`.

    The archive replaces a file at `path` only once it is complete: a write that raises leaves
    that file as it was.

    Raises ValueError when a shard's chunks lie in more than one file (choose a
    smaller shard), and NotImplementedError for a variable with inlined chunks.
    """
    contents: dict[str, Buffer] = {}
    mem = MemoryStore(contents)
    # a virtual dataset's names are strings (xarray's stubs say Hashable)
    virtual = {cast("str", k): v for k, v in vds.variables.items() if isinstance(v.data, ManifestArray)}
    loadable = {k: v for k, v in vds.variables.items() if k not in virtual}
    if loadable:
        _write_loadable(vds, loadable, mem)
    group = zarr.open_group(mem, mode="a", zarr_format=3)

    refs: dict[str, tuple[str, int, bytes]] = {}
    for name, var in virtual.items():
        ma = cast("ManifestArray", var.data)  # as `virtual` holds
        md = ma.metadata
        cps = chunks_per_shard[name]
        sharding = ShardingCodec(
            chunk_shape=md.chunks,
            codecs=list(md.codecs),
            index_codecs=[BytesCodec()],
            index_location=index_location,
        )
        arr = group.create_array(
            name=name,
            shape=md.shape,
            chunks=tuple(c * k for c, k in zip(md.chunks, cps, strict=True)),
            dtype=md.data_type.to_native_dtype(),
            serializer=sharding,
            compressors=None,
            filters=None,
            dimension_names=cast("tuple[str, ...]", var.dims),
            fill_value=md.fill_value,
        )
        update_attributes(arr, var.attrs, encoding=var.encoding)
        if ma.manifest._inlined:  # noqa: SLF001 (virtualizarr has no public accessor)
            raise NotImplementedError("inlined chunks + virtual shards")
        # 16 bytes (offset, nbytes as u64) per inner chunk; no index checksum
        shift = 16 * math.prod(cps) if index_location == "start" else 0
        for sidx, url, end, index in _shard_refs(ma, cps, shift):
            refs[f"{name}/{arr.metadata.encode_chunk_key(sidx)}"] = (url, end, index)
    update_attributes(group, vds.attrs, coords=vds.coords)
    consolidate(mem)

    # the store `save_vzip` writes as the archive is laid out: the bytes values, then each shard's
    # hidden index (unless inline) and its reference, the sources in order of first use
    mapping: dict[str, bytes | Reference] = {k: v.to_bytes() for k, v in sorted(contents.items())}
    late = [k for k in mapping if read_at_open(k, vds)]
    hidden: list[str] = []  # DEFLATE-compressed, read only when a shard is
    sources: dict[Source, int] = {}
    at_start = index_location == "start"
    for k in sorted(refs):
        url, end, index = refs[k]
        if inline_index:
            idx_range = Range(data=index)
        else:
            key = f"{RESERVED_PREFIX}idx/{k}"
            mapping[key] = index
            hidden.append(key)
            idx_range = Range(source=sources.setdefault(Source(key=key), len(sources)), length=len(index))
        file_range = Range(source=sources.setdefault(Source(url=url), len(sources)), offset=0, length=end)
        mapping[k] = Concat((idx_range, file_range) if at_start else (file_range, idx_range))
    store = ReferenceStore(mapping, list(sources), read_at_open=late, compressed=hidden)
    # 0 writes no page index; a NumPy integer is an int, as it was to the writer
    store.save_vzip(path, page_size=None if page_size is None else operator.index(page_size) or None, policy=policy)
