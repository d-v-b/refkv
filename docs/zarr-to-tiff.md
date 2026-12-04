# A Zarr array as a TIFF file

refkv zarrifies files: it presents a TIFF file, say, as a Zarr array whose
chunks are the file's tiles. This example goes the other way. It presents a
Zarr array as a TIFF file whose tiles are the array's chunks, `<store>.tif`,
held as the only key of `<store>.vzip`, a sidecar beside the store. Reading
the key gives a byte-exact TIFF file that tifffile or libtiff opens.
No chunk is copied or decoded. For the forward direction with a stack of
TIFF files, see [tiff-stack.md](tiff-stack.md).

## How it works

- **What the array is, from refkv.** `refkv.build.read(store)` reads the
  store. Its description of the array
  ([spec/stored-array.md §2](../spec/stored-array.md#2-the-description)) gives
  the shape, the chunk grid, the codecs, the fill value and the stored type
  ([§2.6](../spec/stored-array.md#26-the-stored-type)): the elements' kind,
  size and byte order. The example never reads `.zarray` or `zarr.json`.
- **Where each chunk is, from the manifest.** `pa.table(p.manifest())`
  ([§4.3](../spec/stored-array.md#43-the-manifest)) has a row per chunk: its
  coordinates in the grid, and its bytes as ranges of the store's objects, by
  key. `p.object_source(key)` gives each object's source, the URL the sidecar
  names it by.
- **New IFDs, as literal bytes.** The example writes a TIFF header and one IFD
  per page: the size of the image and of its tiles, the bits and format of
  its samples, and the compression. These bytes are one `data` source of the
  sidecar.
- **Tiles, as ranges.** The value of `<store>.tif` is a `Concat` of those
  bytes, then each tile's bytes as ranges of the store's objects, in TIFF's
  order: page by page, row by row. Each IFD's `TileOffsets` point at where its
  tiles land. A Zarr chunk at the array's edge is stored whole, as a TIFF tile
  at the image's edge is, so edge chunks need nothing special.
- **Shards.** A sharded Zarr v3 array's unit, in the description and the
  manifest, is a whole shard, with Zarr's `sharding_indexed` codec as its
  chain. The example reads each shard's index (16 bytes per inner chunk, at
  the shard's end or start) to find its inner chunks, each of which becomes a
  tile. That read is a workaround: the manifest has a row per shard, not per
  inner chunk, so a reader of it must know Zarr's sharding codec.
- **Chunks the store leaves out.** A Zarr store need not write a chunk that is
  all fill value. The example writes one tile of the fill value, encoded as
  the other tiles are, into the literal bytes, and points every missing
  tile at it.
- **The byte order is the stored type's.** A Zarr v2 `>u2` array gives a
  big-endian TIFF file, and so does a Zarr v3 array whose `bytes` codec is
  big-endian.
- **Relative URLs.** As in [tiff-concat.md](tiff-concat.md), the sidecar
  names the store's objects relative to itself, so the store's directory can
  move with it. A local store's objects are `file:` URLs, so the base given to
  `save_vzip` is `file_uri` of the directory, not a bare path.

A chunk becomes a tile only where a TIFF tile can hold its bytes as they are.
Anything else is refused with a ValueError:

- an array not of two axes, nor of three with chunks one plane deep (each
  plane is then a page);
- an array of no elements;
- an array in a zipped store, whose description does not name the array's
  path;
- an array stored in another order than its own (Zarr v2's `F` order, a Zarr
  v3 `transpose` codec);
- elements that are not integers or floats (bool, complex, strings,
  structures);
- chunk sides that are not multiples of 16, which TIFF requires of a tile, or
  chunks or shards of several sizes along an axis (a rectilinear grid);
- codecs that TIFF has no compression for. TIFF can take chunks uncompressed,
  zlib (its compression 8) or Zstandard (50000) alone, so Blosc, gzip and any
  filter are refused, and so are the same inside a shard. Zarr's
  `numcodecs.zlib` and `numcodecs.zstd` are zlib and Zstandard;
- a shard index other than Zarr's default (little-endian, optionally with a
  CRC32C);
- a chunk the store leaves out when no fill value is given, or when its tile
  of the fill value would be more than 2 GiB decoded (even if compressed it
  would be small), which the example does not build;
- planes or chunks of 2³² rows or columns or more, which a TIFF tag of 32
  bits cannot give, and a shard shorter than its own index;
- a TIFF file that a reader with the default policy cannot read as one value
  ([§6.7](../spec/refkv.md#67-reader-policy)): chunks in more than 1024
  objects (reading the TIFF reads each object at least once, and such a
  reader makes at most 1024 reads for one value), or more than 2 GiB (the
  most it takes for one value). The file is therefore always a classic TIFF,
  whose offsets reach 4 GiB. Counting objects is a lower bound: the reader
  counts reads after it coalesces ranges that are close, so a shard whose
  chunks lie far apart can still take more reads than its one object.

A Zarr description has one chain of codecs per array, so the case of chunks
encoded with different codecs does not arise. The example refuses an array
with more than one chain anyway, as any other input could have one.

The same idea would present a chunked array as an HDF5 file: a superblock,
object headers and a chunk B-tree as literal bytes, and each chunk a range.
This example does not do that. TIFF's IFD is a flat list of tags with an
offset table, while HDF5's chunk index is a B-tree whose nodes, keys and
checksums are far more work to write by hand.

## The example

Without arguments, the example first writes three stores to `./zarr_to_tiff/`:
a Zarr v2 array of big-endian integers compressed with zlib, one of whose
chunks the store leaves out; a Zarr v3 stack of five float planes compressed
with Zstandard; and a sharded Zarr v3 array of big-endian integers. With a
store, and the path of an array in it where it holds several, it presents
that array. It then reads each TIFF back with refkv and checks tifffile's
reading of it against zarr-python's reading of the array, byte for byte. The
file is [examples/zarr_to_tiff.py](examples/zarr_to_tiff.py). uv builds refkv
from GitHub, which needs a Rust toolchain, until a release on PyPI has the
manifest and Zarr's stored types:

<!-- include: examples/zarr_to_tiff.py -->
```python
# /// script
# requires-python = ">=3.12"
# dependencies = ["refkv", "tifffile", "imagecodecs", "numpy", "pyarrow", "zarr"]
#
# [tool.uv.sources]
# refkv = { git = "https://github.com/d-v-b/refkv", subdirectory = "python" }
# ///
"""A Zarr array as a TIFF file, saved as a vzip sidecar beside its store: zarrification reversed.

The sidecar holds one key, `<store>.tif`, whose value is a reference: a TIFF header and its IFDs
(literal bytes, a `data` source), then every TIFF tile as the bytes of the Zarr chunk it is, ranges
of the store's objects. Reading the key gives a byte-exact TIFF file, which tifffile or any TIFF
reader opens; no chunk is copied or decoded. What the array is, how its chunks are encoded and
where their bytes are come from refkv's description of the store and its manifest, not from its
metadata documents.

A chunk is a tile as it is only where TIFF can hold its bytes: an array of two axes, or of three
whose first is cut into chunks of one, each plane a page; chunks uncompressed, or compressed with
zlib or Zstandard alone (TIFF's compressions 8 and 50000); chunk sides that are multiples of 16; and
elements that are integers or floats, in the byte order the store holds them in. A sharded Zarr v3
array's inner chunks are tiles, found in each shard's index. Anything else is refused with a
ValueError.

Run with `uv run docs/examples/zarr_to_tiff.py [STORE [ARRAY]]`, ARRAY the array's path in the store
where it holds several. Without STORE, it first writes three stores to ./zarr_to_tiff/: a Zarr v2
array compressed with zlib, one of whose chunks the store leaves out; a Zarr v3 stack of planes
compressed with Zstandard; and a sharded Zarr v3 array of big-endian integers. It saves each
store's sidecar beside the store, reads the TIFF back with refkv, allowing it to read the store's
directory, and checks tifffile's reading of it against zarr-python's reading of the array.
"""

import base64
import io
import math
import posixpath
import struct
import sys
import zlib
from pathlib import Path
from typing import Any

import imagecodecs
import numpy as np
import pyarrow as pa
import tifffile
import zarr
from zarr.codecs import BytesCodec

import refkv
from refkv.build import Parsed, read
from refkv.ir.stored import Codec, Each, FloatType, Given, IntType, StoredArray, Value
from refkv.policy import MAX_GET_BYTES, MAX_READS
from refkv.uri import file_uri

# TIFF's compression, by the names of the codecs of a chunk's chain
COMPRESSION = {(): 1, ("zlib",): 8, ("zstd",): 50000}
# a shard's inner codecs are Zarr v3's own, kept in the sharding codec's parameters: those of them
# that compress, by the name of the IR's codec of the same encoding
INNER = {"zstd": "zstd", "numcodecs.zstd": "zstd", "numcodecs.zlib": "zlib"}
MISSING = 2**64 - 1  # a shard index's offset and length of a chunk the shard leaves out

type Bytes = list[tuple[int, int, int]]  # ranges (source, offset, length): one chunk's bytes, in order


def label(codec: Codec) -> str:
    """A codec as the manifest labels it: its name, or a `source` codec's format and id."""
    if codec.name != "source":
        return codec.name
    return f"{param(codec, 'format')}:{param(codec, 'id')}"


def param(codec: Codec, name: str) -> Any:
    """A codec's parameter that is a value: Zarr gives no parameter as a place."""
    p = codec.parameters[name]
    assert isinstance(p, Value)
    return p.value


def compression(chain: tuple[Codec, ...], where: str) -> tuple[int, dict[str, Any] | None]:
    """TIFF's compression of the chunks of an array encoded with `chain`, and the sharding codec's
    parameters, where the units are shards of chunks."""
    names = tuple(c.name for c in chain)
    if names in COMPRESSION:
        return COMPRESSION[names], None
    if names == ("source",) and param(chain[0], "id") == "sharding_indexed":
        shard = param(chain[0], "parameters")
        inner = [c["name"] for c in shard["codecs"]]
        index = [(c["name"], c.get("configuration", {}).get("endian", "little")) for c in shard["index_codecs"]]
        if index not in ([("bytes", "little")], [("bytes", "little"), ("crc32c", "little")]):
            raise ValueError(f"{where}: a shard index encoded with {index}, which this example does not read")
        rest = tuple(INNER.get(n, n) for n in inner[1:])
        if inner[:1] == ["bytes"] and rest in COMPRESSION:
            return COMPRESSION[rest], shard
        raise ValueError(f"{where}: inner chunks encoded with {' | '.join(inner)}, which a TIFF tile cannot hold")
    labels = " | ".join(label(c) for c in chain)
    raise ValueError(f"{where}: chunks encoded with {labels}, which a TIFF tile cannot hold")


def array_at(p: Parsed, node: str | None) -> StoredArray:
    """The description of the array at `node` in the store (`""` its root), or of its only array: an
    array is described at the key of its metadata document, below the array's path."""
    arrays = {}
    for a in p.ir.stored_arrays().arrays:
        path, document = posixpath.split(a.path or "")
        if document not in (".zarray", "zarr.json"):  # a zipped store's entry
            raise ValueError(f"an array described at {a.path!r}, which names none of the store's paths: "
                             "this example reads a store of objects, not a zipped one")
        arrays[path] = a
    if node is None and len(arrays) == 1:
        return next(iter(arrays.values()))
    if node is None or node not in arrays:
        raise ValueError(f"name one of the store's arrays: {sorted(arrays)}")
    return arrays[node]


def chunks_of(p: Parsed, a: StoredArray, shard: dict[str, Any] | None) -> dict[tuple[int, ...], Bytes]:
    """The bytes of each chunk the store holds, by its coordinates in the array's chunk grid: a
    unit's parts, or, where the units are shards, each inner chunk's range of its shard, which the
    shard's index gives."""
    rows = [row for row in pa.table(p.manifest()).select(["path", "coords", "parts", "decoded_from"]).to_pylist()
            if row["path"] == a.path]  # an array is its description's path, which Zarr gives each
    chunks: dict[tuple[int, ...], Bytes] = {}
    for row in rows:
        if row["decoded_from"] is not None or any(part["data"] is not None for part in row["parts"]):
            raise ValueError(f"{a.path}: a chunk that is not bytes of the store's objects")
        parts = [(p.object_source(part["object"]), part["start"], part["length"]) for part in row["parts"]]
        if shard is None:
            chunks[tuple(row["coords"])] = parts
            continue
        ((source, start, length),) = parts
        per = [s // c for s, c in zip(unit_shape(a), shard["chunk_shape"], strict=True)]
        n = math.prod(per)
        size = 16 * n + 4 * (len(shard["index_codecs"]) == 2)  # each chunk's offset and length, then a CRC
        if length < size:
            raise ValueError(f"{a.path}: shard {row['coords']} is shorter than its index")
        at = start + (length - size if shard.get("index_location", "end") == "end" else 0)
        index = p.bytes((source, at, size))
        for k in range(n):
            offset, nbytes = struct.unpack_from("<QQ", index, 16 * k)
            if offset == nbytes == MISSING:
                continue
            if offset + nbytes > length:
                raise ValueError(f"{a.path}: shard {row['coords']}'s index names bytes past its end")
            local = np.unravel_index(k, per)
            coords = tuple(int(c * q + j) for c, q, j in zip(row["coords"], per, local, strict=True))
            chunks[coords] = [(source, start + offset, nbytes)]
    return chunks


def unit_shape(a: StoredArray) -> list[int]:
    """The shape of the array's units, of a regular grid."""
    assert a.grid is not None
    return [axis.length for axis in a.grid.axes if isinstance(axis, Each)]


def fill_tile(a: StoredArray, tile: int, code: int) -> bytes:
    """A tile of the array's fill value, encoded as the TIFF's tiles are: for the chunks the store
    leaves out, which each read as the fill value."""
    match a.fill:
        case Given(param=Value(value=str() as element)):  # one element's bytes, base64
            raw = base64.b64decode(element) * tile
        case _:
            raise ValueError(f"{a.path}: a chunk the store leaves out, and no fill value to read it as")
    return bytes({1: raw, 8: zlib.compress(raw), 50000: imagecodecs.zstd_encode(raw)}[code])


def tiff(location: str, node: str | None = None, *, name: str = "array.tif") -> refkv.ReferenceStore:
    """A store of one key, `name`: the array at `node` of the Zarr store at `location` (its only
    array, where `node` is None) as a classic TIFF file whose tiles are the array's chunks.

    Raises ValueError for an array a TIFF's tiles cannot hold as its chunks are: not of two axes, or
    of three with a first cut into chunks of one; stored in another order than its own (Fortran's,
    or after a transpose); of elements that are not integers or floats; with chunk sides that are
    not multiples of 16, or chunks of several sizes along an axis; encoded with codecs TIFF has no
    compression for (Blosc, filters), or with several chains; with a chunk the store leaves out and
    no fill value; of no elements; of planes or chunks of 2**32 rows or columns or more; with a shard
    shorter than its index; in a zipped store, whose arrays it cannot name; with a chunk the store
    leaves out whose tile, decoded, would be more than 2 GiB; and for a TIFF file that a
    reader with the default policy cannot read in one value: chunks in more objects than it reads,
    or more bytes than it takes.
    """
    with read(location) as p:
        a = array_at(p, node)
        where, t = "/" + posixpath.dirname(a.path or ""), a.stored_type
        if a.grid is None or a.shape is None or len(a.chains) != 1:
            raise ValueError(f"{where}: refkv does not model its storage, or it is encoded with several chains")
        if a.grid.edge != "full" or not all(isinstance(axis, Each) for axis in a.grid.axes):
            raise ValueError(f"{where}: chunks of several sizes along an axis")
        if len(a.shape) not in (2, 3):
            raise ValueError(f"{where}: an array of {len(a.shape)} axes, not two, or three as pages")
        if 0 in a.shape:
            raise ValueError(f"{where}: an array of no elements, which a TIFF file cannot hold")
        if a.axes is not None:
            raise ValueError(f"{where}: its chunks hold it in another order than its own")
        if not isinstance(t, (IntType, FloatType)) or (isinstance(t, IntType) and t.bits % 8):
            raise ValueError(f"{where}: elements of type {t}, not integers or floats of whole bytes")
        code, shard = compression(p.ir.stored_arrays().chains[a.chains[0]], where)
        shape = list(shard["chunk_shape"]) if shard is not None else unit_shape(a)
        if any(c < 1 or s % c for s, c in zip(unit_shape(a), shape, strict=True)):
            raise ValueError(f"{where}: inner chunks of {shape}, which do not cut its shards of {unit_shape(a)}")
        if len(shape) == 3 and shape[0] != 1:
            raise ValueError(f"{where}: chunks of {shape[0]} planes; a TIFF page is one")
        length, width = shape[-2:]
        if length % 16 or width % 16:
            raise ValueError(f"{where}: chunks of {length} x {width}; a TIFF tile's sides are multiples of 16")
        if max(*a.shape[-2:], length, width) >= 2**32:
            raise ValueError(f"{where}: planes or chunks of 2**32 rows or columns or more, which TIFF cannot hold")
        planes, (rows, columns) = (a.shape[0] if len(a.shape) == 3 else 1), a.shape[-2:]
        across, down = -(-columns // width), -(-rows // length)
        if 8 * planes * across * down > MAX_GET_BYTES:  # a bound: the header holds each tile's offset and byte count
            raise ValueError(f"{where}: {planes * across * down:,} tiles, whose offsets and byte counts alone are more "
                             f"than {MAX_GET_BYTES:,} bytes, which a reader with the default policy does not take")
        chunks = chunks_of(p, a, shard)
        # every page's tiles, row by row: each chunk's bytes, or None for one the store leaves out (a
        # shard's inner chunks past the array's end are no tile)
        lead = [[z] if len(a.shape) == 3 else [] for z in range(planes)]
        pages = [[chunks.get((*lead[z], i, j)) for i in range(down) for j in range(across)] for z in range(planes)]
        used = sorted({s for page in pages for c in page for s, _, _ in c or ()})
        if len(used) > MAX_READS:
            raise ValueError(f"{where}: chunks in {len(used)} objects; reading the TIFF reads each of them, "
                             f"and a reader with the default policy makes at most {MAX_READS} reads for one value")
        sources = {s: k for k, s in enumerate(used)}  # each object's position in the sidecar's sources
        known = [p.sources[s] for s in used]

    bits = t.bits if isinstance(t, IntType) else {"binary16": 16, "binary32": 32, "binary64": 64}[t.format]
    stored = sum(n for page in pages for c in page if c for _, _, n in c)
    raw = length * width * bits // 8 if any(c is None for page in pages for c in page) else 0
    if raw > MAX_GET_BYTES:  # before building it
        raise ValueError(f"{where}: chunks the store leaves out, whose tile, decoded, would be more than "
                         f"{MAX_GET_BYTES:,} bytes, which this example does not build")
    if raw and code == 1 and stored + raw > MAX_GET_BYTES:  # before building it
        raise ValueError(f"{where}: a TIFF file of more than {MAX_GET_BYTES:,} bytes with its tile for the chunks "
                         "the store leaves out, which a reader with the default policy does not take for one value")
    fill = fill_tile(a, length * width, code) if raw else b""
    order = "<" if t.order in ("little", None) else ">"
    sample_format = 3 if isinstance(t, FloatType) else 2 if t.signed else 1
    tags = [(256, 4, columns), (257, 4, rows), (258, 3, bits), (259, 3, code), (262, 3, 1), (277, 3, 1),
            (284, 3, 1), (322, 4, width), (323, 4, length), (339, 3, sample_format)]

    # the TIFF file's bytes: its tiles', then, once they fit a classic TIFF file's 32-bit offsets, its IFDs'
    total = stored + len(fill)
    size = len(header(order, tags, pages, len(fill))) if total <= MAX_GET_BYTES else 0
    if total + size > MAX_GET_BYTES:
        raise ValueError(f"{where}: a TIFF file of more than {MAX_GET_BYTES:,} bytes, which a reader with the "
                         "default policy does not take for one value")
    head = header(order, tags, pages, len(fill), fill_at=size, data_at=size + len(fill)) + fill
    ranges: list[list[int]] = []  # [source, offset, length], in the file's order
    for page in pages:
        for c in page:
            for s, offset, n in c or ():
                k = sources[s]
                if ranges and ranges[-1][0] == k and ranges[-1][1] + ranges[-1][2] == offset:
                    ranges[-1][2] += n  # the next bytes of the same object: one range
                else:
                    ranges.append([k, offset, n])
    value = refkv.Concat((refkv.Range(source=len(known), offset=0, length=len(head)),
                          *(refkv.Range(source=k, offset=o, length=n) for k, o, n in ranges)))
    return refkv.ReferenceStore({name: value}, [*known, refkv.Source(data=bytes(head))])


def header(order: str, tags: list[tuple[int, int, int]], pages: list[list[Bytes | None]], fill: int, *,
           fill_at: int = 0, data_at: int = 0) -> bytearray:
    """A classic TIFF file's header and its IFDs, one for each page, each followed by its values that
    are not inline: the tiles of the pages follow from `data_at` in order, but those the store leaves
    out, which are the `fill` bytes at `fill_at`. Its length does not depend on `fill_at` or
    `data_at`."""
    head = bytearray((b"II" if order == "<" else b"MM") + struct.pack(f"{order}HI", 42, 0))
    first = 4  # where the offset of the next IFD goes: the header's, then each IFD's
    cursor = data_at
    for page in pages:
        offsets, counts = [], []
        for c in page:
            n = sum(length for *_, length in c) if c else fill
            offsets.append(cursor if c else fill_at)
            counts.append(n)
            cursor += n if c else 0
        entries = sorted([(tag, kind, 1, struct.pack(order + ("H" if kind == 3 else "I"), v)) for tag, kind, v in tags]
                         + [(tag, 4, len(v), struct.pack(f"{order}{len(v)}I", *v))
                            for tag, v in ((324, offsets), (325, counts))])  # TileOffsets, TileByteCounts
        at = len(head)
        struct.pack_into(f"{order}I", head, first, at)
        values_at = at + 2 + 12 * len(entries) + 4
        ifd, rest = bytearray(struct.pack(f"{order}H", len(entries))), bytearray()
        for tag, kind, count, v in entries:
            if len(v) <= 4:
                field = v.ljust(4, b"\0")
            else:
                field = struct.pack(f"{order}I", values_at + len(rest))
                rest += v + b"\0" * (len(v) % 2)  # a value starts on a word boundary
            ifd += struct.pack(f"{order}HHI", tag, kind, count) + field
        first = at + len(ifd)
        ifd += struct.pack(f"{order}I", 0)  # the next IFD: none, unless another page follows
        head += ifd + rest
    return head


def write_stores(root: Path) -> list[Path]:
    """Three Zarr stores under `root`: a Zarr v2 array compressed with zlib, one of whose chunks is
    all fill and so left out; a Zarr v3 stack of planes compressed with Zstandard; and a Zarr v3
    array of big-endian integers in shards of uncompressed chunks, a shard past the array's end."""
    root.mkdir(exist_ok=True)
    y, x = np.mgrid[0:300, 0:200]
    image = ((x * 7 + y * 3) % 4096).astype(">u2")
    image[:64, 64:128] = 7  # all fill: zarr-python does not write the chunk
    v2 = zarr.create_array(root / "v2.zarr", shape=image.shape, chunks=(64, 64), dtype=">u2", zarr_format=2,
                           compressors={"id": "zlib", "level": 6}, fill_value=7, overwrite=True)
    v2[:] = image
    planes = np.stack([np.sin(x / 9.0 + z) * np.cos(y / 13.0) for z in range(5)]).astype("<f4")
    v3 = zarr.create_array(root / "v3.zarr", shape=planes.shape, chunks=(1, 128, 64), dtype="<f4", zarr_format=3,
                           overwrite=True)  # zarr-python's default compressor: Zstandard
    v3[:] = planes
    ints = (image.astype("<i4") - 2048).astype(">i2")
    sharded = zarr.create_array(root / "sharded.zarr", shape=ints.shape, shards=(128, 96), chunks=(32, 48),
                                dtype=">i2", zarr_format=3, serializer=BytesCodec(endian="big"), compressors=None,
                                overwrite=True)
    sharded[:] = ints
    return [root / "v2.zarr", root / "v3.zarr", root / "sharded.zarr"]


def main(store: Path, node: str | None) -> None:
    store = store.resolve()
    name = store.stem + (f"_{node.replace('/', '_')}" if node else "")
    sidecar = store.parent / f"{name}.vzip"
    built = tiff(str(store), node, name=f"{name}.tif")
    # a local store's objects are named by `file:` URLs: written relative to the sidecar, so that the
    # directory can move with it
    print(built.save_vzip(sidecar, relative_to=file_uri(str(store.parent)) + "/"))

    policy = refkv.Policy(prefixes=(store.parent.as_uri() + "/",))
    data = refkv.open(str(sidecar), policy=policy).get(f"{name}.tif")
    assert data is not None
    with tifffile.TiffFile(io.BytesIO(data)) as tf:
        got = np.stack([page.asarray() for page in tf.pages])
        first = tf.pages[0]
        coding = tifffile.COMPRESSION(first.compression).name
        print(f"{name}.tif: {len(data):,} bytes, {len(tf.pages)} pages of {first.shape} {got.dtype}, "
              f"tiles of {first.chunks}, compression {coding}")
    want = np.asarray(zarr.open_array(str(store), path=node or "", mode="r")[...])
    assert got.reshape(want.shape).astype(want.dtype).tobytes() == want.tobytes()
    print(f"{name}.tif equals the Zarr array, byte for byte")


if __name__ == "__main__":
    if len(sys.argv) > 1:
        main(Path(sys.argv[1]), sys.argv[2] if len(sys.argv) > 2 else None)
    else:
        for path in write_stores(Path("zarr_to_tiff")):
            main(path, None)
```

It prints:

```text
.../zarr_to_tiff/v2.vzip: 1 keys, 1 of them references to 20 sources; 928 bytes
v2.tif: 17,923 bytes, 1 pages of (300, 200) uint16, tiles of (64, 64), compression ADOBE_DEFLATE
v2.tif equals the Zarr array, byte for byte
.../zarr_to_tiff/v3.vzip: 1 keys, 1 of them references to 61 sources; 2,102 bytes
v3.tif: 1,120,044 bytes, 5 pages of (300, 200) float32, tiles of (128, 64), compression ZSTD
v3.tif equals the Zarr array, byte for byte
.../zarr_to_tiff/sharded.vzip: 1 keys, 1 of them references to 10 sources; 1,543 bytes
sharded.tif: 154,158 bytes, 1 pages of (300, 200) int16, tiles of (32, 48), compression NONE
sharded.tif equals the Zarr array, byte for byte
```
