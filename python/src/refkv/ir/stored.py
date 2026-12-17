"""The arrays a source stores, at the byte level (spec/stored-array.md
<https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md>), as the IR describes them: the
descriptions, which `refkv._core.Ir.stored_arrays` gives as one JSON document (the chain table and
the list), read here into frozen dataclasses; and the chunk map, which `refkv._core.Ir.chunk_map`
gives as an object of the Arrow PyCapsule interface, read by pyarrow, polars or nanoarrow without
a copy (refkv itself depends on none of them)."""

from __future__ import annotations

import re
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Literal

from refkv import _json
from refkv._narrow import JSON, boolean, integer, mapping, sequence, string


@dataclass(frozen=True)
class ElementPlace:
    """Bytes of an IR element (`member`: for an element in a run's subtree, the run's member it is
    in), or `range`, an (offset, length) within the element's extent (its bytes in its own space)."""

    element: int
    member: int | None
    range: tuple[int, int] | None


@dataclass(frozen=True)
class ExtentPlace:
    """A range of an object by its key (None: the parsed source), from the object's start."""

    object: str | None
    offset: int
    length: int


type Place = ElementPlace | ExtentPlace


@dataclass(frozen=True)
class Value:
    """A parameter given as a value."""

    value: JSON


@dataclass(frozen=True)
class Source:
    """A parameter the codec makes from bytes of the source."""

    place: Place


type Param = Value | Source


@dataclass(frozen=True)
class Codec:
    """A codec of the IR's list, by name, with its parameters. Its parameters are a dict, to read
    and not to change: like a parameter's JSON value, they leave the codec unhashable, but it pickles
    and copies as plain data."""

    name: str
    parameters: Mapping[str, Param]


@dataclass(frozen=True)
class Each:
    """An axis's units, all `length` long, the last cut by the grid's edge."""

    length: int


@dataclass(frozen=True)
class Listed:
    """An axis's units, each one's length in order: a length, or (length, count) for a run."""

    runs: tuple[int | tuple[int, int], ...]


@dataclass(frozen=True)
class Given:
    """A fill value the source gives: one decoded element's bytes."""

    param: Param


type Fill = Literal["format_default"] | Given


@dataclass(frozen=True)
class Sparse:
    """A grid whose source may leave a unit out, which then holds `fill`: None where the source
    gives none (spec/stored-array.md §2.4
    <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#24-sparse-grids-and-the-fill-value>)."""

    fill: Fill | None


@dataclass(frozen=True)
class Grid:
    """How the source cuts an array into units, and, where it may leave a unit out, `sparse`;
    None for a dense grid, whose source stores every unit."""

    axes: tuple[Each | Listed, ...]
    edge: Literal["full", "short"]
    sparse: Sparse | None


@dataclass(frozen=True)
class UnitParameter:
    """Parameter `name` of codec `codec` of the array's chain `chain`, a chunk map column."""

    chain: int
    codec: int
    name: str


@dataclass(frozen=True)
class IntType:
    """An integer of `bits` bits, two's complement where `signed`; `order` for more than 8 bits."""

    bits: int
    signed: bool
    order: Literal["little", "big"] | None


@dataclass(frozen=True)
class FloatType:
    """A floating-point number of an IEEE 754 format."""

    format: Literal["binary16", "binary32", "binary64"]
    order: Literal["little", "big"]


@dataclass(frozen=True)
class BytesType:
    """`size` bytes the IR gives no structure."""

    size: int


@dataclass(frozen=True)
class StructMember:
    """A member of a structure: its name, its offset in bytes from the structure's start, and its
    type."""

    name: str
    offset: int
    type: StoredType


@dataclass(frozen=True)
class StructType:
    """Members at offsets within `size` bytes; bytes no member covers are padding."""

    size: int
    members: tuple[StructMember, ...]


@dataclass(frozen=True)
class ArrayType:
    """A fixed array of elements of one type, its axes the slowest-varying first, in C order."""

    shape: tuple[int, ...]
    of: StoredType


@dataclass(frozen=True)
class BoolType:
    """A truth value over an integer of 8 bits: 0 false, any other true."""

    storage: StoredType


@dataclass(frozen=True)
class ComplexType:
    """A complex number over an array of 2: its real part, then its imaginary part."""

    storage: StoredType


@dataclass(frozen=True)
class StringType:
    """A string of a fixed width, over bytes (`encoding` None, ASCII or UTF-8) or an array of code
    units (UTF-32)."""

    encoding: Literal["ascii", "utf8", "utf32"] | None
    end: Literal["null_padded", "null_terminated", "space_padded"]
    storage: StoredType


@dataclass(frozen=True)
class EnumMember:
    """A named value of an enumeration."""

    name: str
    value: int


@dataclass(frozen=True)
class EnumType:
    """One of named values, over an integer: a value no member names is still the integer's."""

    members: tuple[EnumMember, ...]
    storage: StoredType


@dataclass(frozen=True)
class InstantType:
    """`count` `unit`s from 1970-01-01T00:00:00 UTC, over a signed integer of 64 bits whose least
    value is none."""

    unit: str
    count: int
    storage: StoredType


@dataclass(frozen=True)
class DurationType:
    """`count` `unit`s, over a signed integer of 64 bits whose least value is none."""

    unit: str
    count: int
    storage: StoredType


type StoredType = (IntType | FloatType | BytesType | StructType | ArrayType | BoolType | ComplexType | StringType
                   | EnumType | InstantType | DurationType)
"""What a stored array's elements are as they come out of a chain (spec/stored-array.md §2.6
<https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>): a primitive
type, or a logical one over its `storage`."""


@dataclass(frozen=True)
class StoredArray:
    """An array as the source stores it (spec/stored-array.md §2
    <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#2-the-description>)."""

    element: int
    path: str | None
    index: int | None
    declarations: tuple[Place, ...]
    shape: tuple[int, ...] | None
    """None where the source declares no extent (an HDF5 null dataspace), unlike a scalar's ()"""
    axes: tuple[int, ...] | None
    item_bits: int | None
    pad_from: int | None
    grid: Grid | None
    chains: tuple[int, ...]
    unit_parameters: tuple[UnitParameter, ...]
    stored_type: StoredType | None
    """None where the parser does not say, and always where `item_bits` is None"""

    @property
    def fill(self) -> Fill | None:
        """The fill of its grid, where the grid is sparse and the source gives one."""
        return None if self.grid is None or self.grid.sparse is None else self.grid.sparse.fill


@dataclass(frozen=True)
class Stored:
    """An IR's stored arrays (spec/stored-array.md §6
    <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir>): the chain table,
    each chain a tuple of codecs, and the descriptions."""

    chains: tuple[tuple[Codec, ...], ...]
    arrays: tuple[StoredArray, ...]


def _members(m: Mapping[str, JSON], want: frozenset[str], where: str) -> Mapping[str, JSON]:
    """The object `m` found at `where`, whose members must be exactly `want`; ValueError naming the
    missing and the unknown ones."""
    if set(m) != want:
        missing, unknown = sorted(want - set(m)), sorted(set(m) - want)
        parts = [f"missing {', '.join(missing)}"] if missing else []
        parts += [f"unknown {', '.join(unknown)}"] if unknown else []
        raise ValueError(f"{where or 'stored arrays'}: {'; '.join(parts)}")
    return m


def _count(v: JSON, where: str, least: int = 0) -> int:
    """`v` as an integer of at least `least` (0: a count, 1: a length)."""
    i = integer(v, where)
    if i < least:
        raise ValueError(f"{where}: {i} is below {least}")
    return i


def _optional(v: JSON, where: str, least: int = 0) -> int | None:
    return None if v is None else _count(v, where, least)


def _counts(v: JSON, where: str) -> tuple[int, ...]:
    return tuple(_count(x, f"{where}[{k}]") for k, x in enumerate(sequence(v, where)))


def _pair(v: JSON, where: str, least: tuple[int, int] = (0, 0)) -> tuple[int, int]:
    s = sequence(v, where)
    if len(s) != 2:
        raise ValueError(f"{where}: expected two integers, got {len(s)}")
    return _count(s[0], f"{where}[0]", least[0]), _count(s[1], f"{where}[1]", least[1])


# a base64 string with its padding (RFC 4648 section 4), as spec/stored-array.json's pattern
_BASE64 = re.compile(r"(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?")
_ELEMENT = frozenset({"element", "member", "range"})
_EXTENT = frozenset({"object", "offset", "length"})


def _place(v: JSON, where: str) -> Place:
    m = mapping(v, where)
    if "element" in m:
        _members(m, _ELEMENT, where)
        r = m["range"]
        return ElementPlace(_count(m["element"], f"{where}.element"), _optional(m["member"], f"{where}.member"),
                            None if r is None else _pair(r, f"{where}.range"))
    if "object" in m:
        _members(m, _EXTENT, where)
        o = m["object"]
        return ExtentPlace(None if o is None else string(o, f"{where}.object"), _count(m["offset"], f"{where}.offset"),
                           _count(m["length"], f"{where}.length"))
    raise ValueError(f"{where}: a place names neither an element nor an object")


def _param(v: JSON, where: str) -> Param:
    m = mapping(v, where)
    if set(m) == {"value"}:
        return Value(m["value"])
    if set(m) == {"source"}:
        return Source(_place(m["source"], f"{where}.source"))
    raise ValueError(f"{where}: a parameter is exactly one of value and source, not {sorted(m)}")


def _codec(v: JSON, where: str) -> Codec:
    m = _members(mapping(v, where), frozenset({"name", "parameters"}), where)
    params = mapping(m["parameters"], f"{where}.parameters")
    return Codec(string(m["name"], f"{where}.name"),
                 {k: _param(p, f"{where}.parameters.{k}") for k, p in params.items()})


def _run(v: JSON, where: str) -> int | tuple[int, int]:
    return _count(v, where, 1) if isinstance(v, int) else _pair(v, where, (1, 2))


def _axis(v: JSON, where: str) -> Each | Listed:
    m = mapping(v, where)
    if set(m) == {"each"}:
        return Each(_count(m["each"], f"{where}.each", 1))
    if set(m) == {"list"}:
        runs = sequence(m["list"], f"{where}.list")
        return Listed(tuple(_run(r, f"{where}.list[{k}]") for k, r in enumerate(runs)))
    raise ValueError(f"{where}: an axis is exactly one of each and list, not {sorted(m)}")


def _grid(v: JSON, where: str) -> Grid | None:
    if v is None:
        return None
    m = _members(mapping(v, where), frozenset({"axes", "edge", "sparse"}), where)
    edge = string(m["edge"], f"{where}.edge")
    if edge not in ("full", "short"):
        raise ValueError(f"{where}.edge: {edge!r} is neither 'full' nor 'short'")
    units = tuple(_axis(a, f"{where}.axes[{k}]") for k, a in enumerate(sequence(m["axes"], f"{where}.axes")))
    return Grid(units, "full" if edge == "full" else "short", _sparse(m["sparse"], f"{where}.sparse"))


def _sparse(v: JSON, where: str) -> Sparse | None:
    if v is None:
        return None
    fill = _members(mapping(v, where), frozenset({"fill"}), where)["fill"]
    return Sparse(None if fill is None else _fill(fill, f"{where}.fill"))


def _fill(v: JSON, where: str) -> Fill:
    if v == "format_default":
        return "format_default"
    if isinstance(v, str):
        raise ValueError(f"{where}: {v!r} is not a fill")  # noqa: TRY004 (a string, of no form a fill has)
    m = _members(mapping(v, where), frozenset({"given"}), where)
    p = _param(m["given"], f"{where}.given")
    if isinstance(p, Value) and not _BASE64.fullmatch(string(p.value, f"{where}.given.value")):
        raise ValueError(f"{where}.given.value: not base64")
    return Given(p)


def _unit_parameter(v: JSON, where: str) -> UnitParameter:
    m = _members(mapping(v, where), frozenset({"chain", "codec", "name"}), where)
    return UnitParameter(_count(m["chain"], f"{where}.chain"), _count(m["codec"], f"{where}.codec"),
                         string(m["name"], f"{where}.name"))


def _one_of[T: str](v: JSON, allowed: tuple[T, ...], where: str) -> T:
    s = string(v, where)
    for a in allowed:
        if s == a:
            return a
    raise ValueError(f"{where}: {s!r} is not one of {', '.join(allowed)}")


_ORDERS = ("little", "big")
_UNITS = ("Y", "M", "W", "D", "h", "m", "s", "ms", "us", "ns", "ps", "fs", "as")
_TYPE_MEMBERS = {
    "int": frozenset({"kind", "bits", "signed", "order"}),
    "float": frozenset({"kind", "format", "order"}),
    "bytes": frozenset({"kind", "size"}),
    "struct": frozenset({"kind", "size", "members"}),
    "array": frozenset({"kind", "shape", "of"}),
    "bool": frozenset({"kind", "storage"}),
    "complex": frozenset({"kind", "storage"}),
    "string": frozenset({"kind", "encoding", "end", "storage"}),
    "enum": frozenset({"kind", "members", "storage"}),
    "instant": frozenset({"kind", "unit", "count", "storage"}),
    "duration": frozenset({"kind", "unit", "count", "storage"}),
}


def _type(v: JSON, where: str) -> StoredType:
    """The stored type `v` (at `where`), read a level at a time: each type and the types it holds
    checked first, outermost first, then each made once those it holds are."""
    # each type: its kind, its members, where it is, and the types it holds (their places in `found`)
    found: list[tuple[str, Mapping[str, JSON], str, list[int]]] = []
    todo: list[tuple[JSON, str, int]] = [(v, where, -1)]
    while todo:
        t, at, parent = todo.pop()
        o = mapping(t, at)
        if "kind" not in o:
            raise ValueError(f"{at}: missing kind")
        kind = _one_of(o["kind"], tuple(_TYPE_MEMBERS), f"{at}.kind")
        if parent >= 0:
            found[parent][3].append(len(found))
        found.append((kind, _members(o, _TYPE_MEMBERS[kind], at), at, []))
        todo.extend(reversed(_held(kind, found[-1][1], at, len(found) - 1)))
    made: list[StoredType | None] = [None] * len(found)
    for k in reversed(range(len(found))):
        kind, m, at, held = found[k]
        made[k] = _made(kind, m, at, [t for t in (made[h] for h in held) if t is not None])
    return made[0]  # type: ignore[return-value]


def _held(kind: str, m: Mapping[str, JSON], where: str, k: int) -> list[tuple[JSON, str, int]]:
    """The types a type of `kind` and members `m` holds, in order: its members' types (a struct),
    what it is an array of, or its storage; each with where it is and `k`, the type's place."""
    match kind:
        case "int" | "float" | "bytes":
            return []
        case "struct":
            held = []
            for i, x in enumerate(sequence(m["members"], f"{where}.members")):
                at = f"{where}.members[{i}]"
                mm = _members(mapping(x, at), frozenset({"name", "offset", "type"}), at)
                held.append((mm["type"], f"{at}.type", k))
            return held
        case "array":
            return [(m["of"], f"{where}.of", k)]
    return [(m["storage"], f"{where}.storage", k)]


def _made(kind: str, m: Mapping[str, JSON], where: str, held: list[StoredType]) -> StoredType:
    """The type of `kind` and members `m`, at `where`, of `held`, the types it holds ([`_held`])."""
    match kind:
        case "int":
            order = m["order"]
            return IntType(_count(m["bits"], f"{where}.bits", 1), boolean(m["signed"], f"{where}.signed"),
                           None if order is None else _one_of(order, _ORDERS, f"{where}.order"))
        case "float":
            return FloatType(_one_of(m["format"], ("binary16", "binary32", "binary64"), f"{where}.format"),
                             _one_of(m["order"], _ORDERS, f"{where}.order"))
        case "bytes":
            return BytesType(_count(m["size"], f"{where}.size"))
        case "struct":
            members = []
            for k, (x, t) in enumerate(zip(sequence(m["members"], f"{where}.members"), held, strict=True)):
                at = f"{where}.members[{k}]"
                mm = _members(mapping(x, at), frozenset({"name", "offset", "type"}), at)
                members.append(StructMember(string(mm["name"], f"{at}.name"), _count(mm["offset"], f"{at}.offset"), t))
            return StructType(_count(m["size"], f"{where}.size"), tuple(members))
        case "array":
            shape = _counts(m["shape"], f"{where}.shape")
            if not shape:
                raise ValueError(f"{where}.shape: an array of no axes")
            return ArrayType(shape, held[0])
    (storage,) = held
    match kind:
        case "bool":
            return BoolType(storage)
        case "complex":
            return ComplexType(storage)
        case "string":
            encoding = m["encoding"]
            return StringType(
                None if encoding is None else _one_of(encoding, ("ascii", "utf8", "utf32"), f"{where}.encoding"),
                _one_of(m["end"], ("null_padded", "null_terminated", "space_padded"), f"{where}.end"), storage)
        case "enum":
            members = []
            for k, x in enumerate(sequence(m["members"], f"{where}.members")):
                at = f"{where}.members[{k}]"
                mm = _members(mapping(x, at), frozenset({"name", "value"}), at)
                members.append(EnumMember(string(mm["name"], f"{at}.name"), integer(mm["value"], f"{at}.value")))
            return EnumType(tuple(members), storage)
        case "instant":
            return InstantType(_one_of(m["unit"], _UNITS, f"{where}.unit"), _count(m["count"], f"{where}.count", 1),
                               storage)
    return DurationType(_one_of(m["unit"], _UNITS, f"{where}.unit"), _count(m["count"], f"{where}.count", 1), storage)


_ARRAY = frozenset({"element", "path", "index", "declarations", "shape", "axes", "item_bits", "pad_from", "grid",
                    "chains", "unit_parameters", "stored_type"})


def _array(v: JSON, where: str) -> StoredArray:
    m = _members(mapping(v, where), _ARRAY, where)
    path, axes, shape = m["path"], m["axes"], m["shape"]
    declarations = sequence(m["declarations"], f"{where}.declarations")
    ups = sequence(m["unit_parameters"], f"{where}.unit_parameters")
    return StoredArray(
        element=_count(m["element"], f"{where}.element"),
        path=None if path is None else string(path, f"{where}.path"),
        index=_optional(m["index"], f"{where}.index"),
        declarations=tuple(_place(p, f"{where}.declarations[{k}]") for k, p in enumerate(declarations)),
        shape=None if shape is None else _counts(shape, f"{where}.shape"),
        axes=None if axes is None else _counts(axes, f"{where}.axes"),
        item_bits=_optional(m["item_bits"], f"{where}.item_bits", 1),
        pad_from=_optional(m["pad_from"], f"{where}.pad_from"),
        grid=_grid(m["grid"], f"{where}.grid"),
        chains=_counts(m["chains"], f"{where}.chains"),
        unit_parameters=tuple(_unit_parameter(u, f"{where}.unit_parameters[{k}]") for k, u in enumerate(ups)),
        stored_type=None if m["stored_type"] is None else _type(m["stored_type"], f"{where}.stored_type"),
    )


def read_type(v: JSON) -> StoredType:
    """The stored type a JSON value writes (spec/stored-array.md §2.6
    <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>): a
    description's `stored_type`, or a value codec's `output`. TypeError and ValueError as `read`'s."""
    return _type(v, "stored type")


def read(document: str) -> Stored:
    """The stored arrays of the JSON document `refkv._core.Ir.stored_arrays` gives, held to
    spec/stored-array.json: TypeError for a value of another type, ValueError for an object whose
    members are not exactly its form's or a value the schema refuses (a negative integer, a length
    of 0, a run of fewer than two units, a fill value that is not base64)."""
    doc = _members(mapping(_json.loads(document), "stored arrays"), frozenset({"chains", "arrays"}), "")
    chains = sequence(doc["chains"], "chains")
    arrays = sequence(doc["arrays"], "arrays")
    return Stored(
        tuple(tuple(_codec(c, f"chains[{k}][{j}]") for j, c in enumerate(sequence(chain, f"chains[{k}]")))
              for k, chain in enumerate(chains)),
        tuple(_array(a, f"arrays[{k}]") for k, a in enumerate(arrays)),
    )
