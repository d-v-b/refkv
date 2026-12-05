"""`stored_array`: an array the IR describes (spec/stored-array.md
<https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md>), as a Zarr array of the units the
source stores, their bytes referenced where they lie.

A stored array is the IR's account of one array of the source at the byte level: its shape, how
the source cuts it into units, the codecs that decode a unit, and a map of the units it holds. It
says nothing of an output. This routine is the plainest projection of one: the same shape and the
same units, each a chunk. Its data type is the one refkv's convention presents the stored type
as, unless the caller gives one: what a profile's routine reads of the source's declarations,
where the description has no stored type. refkv's own profiles decide more
on top (other chunks, shards, a presentation of strings), and so may any other layout."""

from __future__ import annotations

import base64
import math
import struct
from collections.abc import Mapping, Sequence
from typing import TYPE_CHECKING, Any

from refkv.ir.stored import Codec, Each, Given, StoredArray
from refkv.ir.stored import Source as ParamSource
from refkv.ir.stored import Value as ParamValue

from .values import Array, Value

if TYPE_CHECKING:
    from .read import Parsed

__all__ = ["stored_array", "zarr_codecs"]


# the IR's codecs whose encoding a numcodecs codec decodes as it is, by the codec's id
_NUMCODECS = {"zlib": "zlib", "gzip": "gzip", "bzip2": "bz2", "zstd": "zstd", "blosc": "blosc", "xz": "lzma"}
# the numcodecs codecs that take bytes to bytes, which may follow `bytes`: compressors and checksums
_BYTES_TO_BYTES = frozenset({"zlib", "gzip", "bz2", "lzma", "lz4", "zstd", "blosc", "shuffle", "crc32", "crc32c",
                             "adler32", "fletcher32", "jenkins_lookup3"})
# the IR's value codecs, which take the stored elements to the values the source declares and come
# first in a chain (spec/stored-array.md §3.1
# <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#31-chains>)
_VALUE_CODECS = frozenset({"scale_offset"})


def _zarr_codec(codec: Codec) -> dict[str, Any]:
    """The Zarr v3 codec that undoes one codec of the IR's chain, or ValueError."""
    params = codec.parameters
    if codec.name in _NUMCODECS:
        return {"name": f"numcodecs.{_NUMCODECS[codec.name]}", "configuration": {}}
    size = params.get("element_size")
    if codec.name == "shuffle" and isinstance(size, ParamValue):
        return {"name": "numcodecs.shuffle", "configuration": {"elementsize": size.value}}
    if codec.name == "source":
        fmt, cid = (p.value if isinstance(p, ParamValue) else None for p in (params.get("format"), params.get("id")))
        given = params.get("parameters")
        conf = given.value if isinstance(given, ParamValue) and isinstance(given.value, dict) else {}
        # a Zarr profile's codec the IR's list has no name for is the document's own
        if fmt == "zarr2" and cid in _BYTES_TO_BYTES:
            return {"name": f"numcodecs.{cid}", "configuration": conf}
        if fmt == "zarr3" and isinstance(cid, str) and (
                cid in ("crc32c", "gzip", "zstd", "blosc") or cid.removeprefix("numcodecs.") in _BYTES_TO_BYTES):
            return {"name": cid, "configuration": conf} if isinstance(given, ParamValue) else {"name": cid}
        raise ValueError(f"no Zarr codec after bytes for the source codec {cid!r} of {fmt!r}")
    raise ValueError(f"no Zarr codec yet for the IR's codec {codec.name}")


def zarr_codecs(chain: Sequence[Codec]) -> list[dict[str, Any]]:
    """The Zarr v3 bytes-to-bytes codecs that undo the IR's codec chain `chain`
    (spec/stored-array.md §3 <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#3-codecs>),
    in Zarr's order: the codecs after `bytes` of an array whose units are encoded with it. A chain
    lists the steps in encoding order, as Zarr lists its codecs. A codec of the list that numcodecs
    decodes is its numcodecs codec (`zlib`, `gzip`, `bzip2`, `zstd`, `blosc`, `xz`, and `shuffle`
    of an element size given as a value); a `source` codec of a Zarr profile, a codec of the
    store's own that takes bytes to bytes, is that codec as the document configures it. ValueError
    for any other: a Zarr filter or serializer (which takes an array, not bytes), and a codec
    numcodecs does not have.

    The value codecs a chain begins with (`scale_offset`) are left out: these codecs give the
    elements as the source stores them, whose type the IR's stored type is, and the values the
    source declares from them are a layout's to present."""
    k = 0
    while k < len(chain) and chain[k].name in _VALUE_CODECS:
        k += 1
    return [_zarr_codec(c) for c in chain[k:]]


def _lengths(axis: object, length: int, short: bool) -> int | list[Any]:
    """A storage axis's chunk lengths, as `Array.chunk_shape` takes them: an int for units of one
    length (a regular grid's), or the lengths as a list (a rectilinear one's)."""
    if isinstance(axis, Each):
        n = axis.length
        # under `short`, a last unit the axis's end cuts is stored cut: its own length
        if short and length % n and length > n:
            return [[n, length // n] if length // n > 1 else n, length % n]
        return min(n, length) if short and length else n
    runs = [list(r) if isinstance(r, tuple) else r for r in axis.runs]  # type: ignore[attr-defined]
    return runs or 1  # an axis of no units: any chunk length does


def _fill(parsed: Parsed, a: StoredArray, presented: Mapping[str, Any], where: str) -> object:
    """The Zarr fill value of `a`'s sparse grid's fill, of the data type `presented`
    (`Ir.presented_type`), or ValueError for one this cannot give."""
    match a.fill:
        case Given(param=ParamValue(value=str() as element)):  # the bytes, base64
            raw = base64.b64decode(element)
        case Given(param=ParamSource(place=place)):  # the bytes, where the source holds them
            ref = parsed.place(place)
            raw = parsed.bytes((ref.source, ref.offset, ref.length))
        case _:  # none the source gives, or its format's default, zero bytes
            return presented["fill_value"]
    size = (a.item_bits or 0) // 8
    if len(raw) != size:
        raise ValueError(f"{where}: a fill value of {len(raw)} bytes, for elements of {size}")
    if not any(raw):
        return presented["fill_value"]
    kind = presented["data_type"]
    if presented["trailing"]:
        raise ValueError(f"{where}: a fill value of bytes, which the caller gives as fill_value")
    # each number's `struct` format: a complex number's is its two parts'
    numbers = {"bool": "?", "int8": "b", "uint8": "B", "int16": "h", "uint16": "H", "int32": "i", "uint32": "I",
               "int64": "q", "uint64": "Q", "float16": "e", "float32": "f", "float64": "d", "complex64": "ff",
               "complex128": "dd"}
    if not isinstance(kind, str) or kind not in numbers:
        raise ValueError(f"{where}: a fill value of type {kind}, which the caller gives as fill_value")
    order = ">" if presented["endian"] == "big" else "<"
    values = [_number(x) for x in struct.unpack(order + numbers[kind], raw)]
    return values if kind.startswith("complex") else values[0]


def _number(x: object) -> object:
    """A fill value's number as Zarr's JSON writes it: a float that is not finite as a string (a
    NaN's payload is not kept: zarr-python takes no hex fill value for a float)."""
    if isinstance(x, float) and not math.isfinite(x):
        return "NaN" if math.isnan(x) else "Infinity" if x > 0 else "-Infinity"
    return x


def stored_array(parsed: Parsed, array: int, data_type: str | Mapping[str, Any] | None = None, *,
                 endian: str | None = None,
                 inner_shape: Sequence[int] = (), fill_value: object = None,
                 dimension_names: Sequence[str | None] | None = None,
                 attributes: Mapping[str, Any] | None = None) -> Array:
    """The stored array at position `array` of `parsed.ir.stored_arrays().arrays`, as a Zarr v3
    `Array` of the units the source stores:

    - its shape is the source's, in the source's own order of the axes; where the storage order
      differs (`axes`: a Fortran-order array), a `transpose` codec comes first, so that a chunk
      decodes from the bytes as stored;
    - its chunk grid is the description's grid: regular where every unit of an axis has one
      length, rectilinear otherwise (a last unit stored cut, under the `short` edge);
    - its chunks are the chunk map's units, at their coordinates, each the value of the bytes that
      hold it (`Parsed.unit`);
    - its codecs are `bytes`, of the byte order `endian` (`"little"`, `"big"`, or None for a type
      that has none), then the Zarr codecs of its chain (`zarr_codecs`, which leaves out its value
      codecs: the chunks decode to the elements the source stores).

    `data_type` is the Zarr v3 data type of an element. When None, it is the one refkv's
    convention presents the array's stored type as (`Ir.presented_type`), and so are `endian` and
    `inner_shape` where the caller leaves them out (an empty `inner_shape`, or a None `endian`, is
    left out: a caller who gives either takes care that it agrees with the stored type). Its
    `fill_value`, where the caller leaves it out, is a sparse grid's fill (`StoredArray.fill`):
    the type's zero for the format's default or zero bytes, the number for a given integer, float,
    complex number or truth value, and the type's zero where the source gives no fill value or one
    the IR cannot express (its declarations hold it). Otherwise the caller gives what a profile's
    routine reads of the source's declarations (`refkv.formats.npy.routines.npy_array_type` for a
    NumPy header): `data_type`; `endian`; and `inner_shape`, trailing axes that the data type's
    presentation adds to each element (a `uint8` presentation of fixed-length bytes adds their
    length). `fill_value` is the data type's zero when None. `dimension_names`, in the array's
    order, and `attributes` are the caller's.

    ValueError for an array whose storage the IR does not model (no grid, or no extent: a
    description a profile may still present, from the declaring structure), whose
    elements are not whole bytes, whose units are encoded with more than one chain or skip codecs
    of it, whose chain has no Zarr codecs yet, or whose units lie in a derived space (a deflated
    `.npz` member's data, which only its stream, decoded, holds: `Parsed.unit`); and, where
    `data_type` is None, for an array of no stored type, or of one the convention presents no data
    type of, and, with no `fill_value`, for a nonzero fill the source gives of another type or
    one that is not one element's bytes."""
    stored = parsed.ir.stored_arrays()
    if not 0 <= array < len(stored.arrays):
        raise ValueError(f"no stored array {array}: the IR describes {len(stored.arrays)}")
    a: StoredArray = stored.arrays[array]
    where = a.path or f"element {a.element}"
    if a.grid is None or a.shape is None:
        raise ValueError(f"{where}: the IR does not model this array's storage (it has no grid)")
    if a.item_bits is None or a.item_bits % 8:
        raise ValueError(f"{where}: its elements are {a.item_bits} bits, not whole bytes")
    if len(a.chains) != 1:
        raise ValueError(f"{where}: its units are encoded with {len(a.chains)} chains, not one")
    if data_type is None:
        try:
            presented = parsed.ir.presented_type(array)
        except ValueError as e:
            raise ValueError(f"{where}: refkv's convention presents no data type of its stored type: {e}") from None
        if presented is None:
            raise ValueError(f"{where}: it has no stored type, so the caller gives its data type")
        data_type = presented["data_type"]
        endian = endian or presented["endian"]
        inner_shape = inner_shape or ([presented["trailing"]] if presented["trailing"] else ())
        fill_value = _fill(parsed, a, presented, where) if fill_value is None else fill_value
    n = len(a.shape)
    # storage axis i is the source's axis axes[i]
    axes = list(a.axes) if a.axes is not None else list(range(n))
    inner = [int(x) for x in inner_shape]
    short = a.grid.edge == "short"
    lengths = [_lengths(axis, a.shape[i], short) for i, axis in enumerate(a.grid.axes)]
    shape: list[int] = [0] * n
    chunk_shape: list[Any] = [1] * n
    for i, at in enumerate(axes):
        shape[at], chunk_shape[at] = a.shape[i], lengths[i]
    codecs: list[dict[str, Any]] = []
    if a.axes is not None:
        codecs.append({"name": "transpose", "configuration": {"order": [*axes, *range(n, n + len(inner))]}})
    codecs.append({"name": "bytes", "configuration": {"endian": endian}} if endian else {"name": "bytes"})
    codecs += zarr_codecs(stored.chains[a.chains[0]])
    chunks: dict[tuple[int, ...], Value] = {}
    for unit in parsed.ir.units(array):
        if unit.chain is not None or unit.skips:
            raise ValueError(f"{where}: the unit at {unit.coords} is encoded apart from its array's chain")
        coords = [0] * n
        for i, at in enumerate(axes):
            coords[at] = unit.coords[i]
        chunks[*coords, *([0] * len(inner))] = parsed.unit(unit)
    return Array([*shape, *inner], data_type if isinstance(data_type, str) else dict(data_type),
                 [*chunk_shape, *inner], codecs, dict(chunks), fill_value,
                 None if dimension_names is None else list(dimension_names),
                 None if attributes is None else dict(attributes))
