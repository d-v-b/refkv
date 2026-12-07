"""refkv's intermediate representation (design/ARCHITECTURE.md §3
<https://github.com/d-v-b/refkv/blob/main/design/ARCHITECTURE.md#3-proposal-an-intermediate-representation>),
as the Rust core (rust/refkv-core, the `refkv._core` module) gives it: the IR a run parses (`Ir`,
its elements' kinds `Kind` and its stored arrays' units `Unit`), the core's sniffing of a file's
format (`sniff`), the built-in outputs it projects, a file run's or a store run's (`output.py`, into
`Output`), and the reader of the IR's stored-array descriptions (`stored.py`;
spec/stored-array.md <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md>). The host
that reads the input and drives the runs is `refkv.host` (`refkv.host.planner`, `refkv.host.runs`)."""

from __future__ import annotations

import dataclasses
import enum
from typing import Any

from refkv import _core, _json
from refkv.errors import rejection
from refkv.ir.stored import Stored
from refkv.ir.stored import read as _read_stored

__all__ = ["Ir", "Kind", "Unit", "Value", "sniff"]


class Kind(enum.IntEnum):
    """An IR element's kind (design/IR.md §1
    <https://github.com/d-v-b/refkv/blob/main/design/IR.md#1-elements>), as `Ir.kind`
    gives it."""

    STRUCT = 0
    VALUE = 1
    DATA = 2
    DERIVED = 3
    ALIAS = 4
    GAP = 5
    OBJECT = 6  # a store IR's object: a file of a file read as a store, or an object of a store


# A decoded IR value (`Ir.value`), as `refkv._core` gives it.
type Value = int | float | str | bytes | list[Value] | dict[str, Value]


class Ir:
    """A source's IR (design/IR.md
    <https://github.com/d-v-b/refkv/blob/main/design/IR.md>): the elements of
    `refkv._core.Ir`, each with its path, kind, type, extent, value and children, and `at(path)`,
    an element's index by its path. The IR a plugin's layout is given (`refkv.layouts`)."""

    def __init__(self, core: _core.Ir) -> None:
        self._core = core
        self._paths: dict[str, int] | None = None

    def __len__(self) -> int:
        return len(self._core)

    def __getattr__(self, name: str) -> object:
        return getattr(self._core, name)

    # the per-element reads, typed (refkv/_core.pyi says what each gives); a ValueError for no element `i`
    def limit(self, name: str) -> int:
        """A profile's budget `name` as the parse kept it (`refkv._core.Ir.limit`)."""
        return self._core.limit(name)

    def kind(self, i: int) -> int:
        """The element's kind, a `Kind`."""
        return self._core.kind(i)

    def parent(self, i: int) -> int:
        return self._core.parent(i)

    def name(self, i: int) -> str:
        return self._core.name(i)

    def path(self, i: int) -> str:
        return self._core.path(i)

    def key(self, i: int) -> str:
        """The key of an object or directory of a store's IR as the store lists it (`path` escapes names)."""
        return self._core.key(i)

    def type(self, i: int) -> str:
        return self._core.type(i)

    def space(self, i: int) -> int:
        return self._core.space(i)

    def extent(self, i: int) -> tuple[int, int]:
        return self._core.extent(i)

    def run(self, i: int) -> tuple[int, int] | None:
        """Where element `i` is a run's root (design/IR.md §1
        <https://github.com/d-v-b/refkv/blob/main/design/IR.md#1-elements>), the run's member count and
        stride: member j's extents are member 0's, j strides further. None for any other element."""
        return self._core.run(i)

    def form(self, i: int) -> str | None:
        return self._core.form(i)

    def forms(self) -> list[str]:
        return self._core.forms()

    def target(self, i: int) -> int:
        """What an alias names, or -1."""
        return self._core.target(i)

    def raw(self, i: int) -> bytes | None:
        return self._core.raw(i)

    def value(self, i: int) -> Value | None:
        return self._core.value(i)

    def children(self, i: int) -> list[int]:
        return self._core.children(i)

    def child(self, i: int, name: str) -> int | None:
        return self._core.child(i, name)

    def members(self, i: int) -> tuple[list[int], list[int], list[int], list[int]]:
        """The data members of element `i`, runs expanded: (name index, start, length, form id)."""
        return self._core.members(i)

    def columns(self) -> dict[str, bytes]:
        """The dense columns as little-endian bytes (refkv/_core.pyi)."""
        return self._core.columns()

    def shared(self) -> list[bytes]:
        return self._core.shared()

    def object_bases(self) -> list[tuple[str, int, int]]:
        return self._core.object_bases()

    def stored_arrays(self) -> Stored:
        """The arrays the source stores, as the IR describes them (spec/stored-array.md
        <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md>): the chain table and the
        descriptions."""
        return _read_stored(self._core.stored_arrays())

    def stored_arrays_json(self) -> str:
        """The arrays the source stores in their JSON form (spec/stored-array.md §2.5
        <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#25-the-json-form>), one
        document, which spec/stored-array.json is the schema of: what `stored_arrays` reads."""
        return self._core.stored_arrays()

    def presented_type(self, array: int) -> dict[str, Any] | None:
        """The Zarr v3 data type that refkv's convention presents the elements of the stored array at
        position `array` of `stored_arrays().arrays` as, from its stored type alone: `data_type`,
        `fill_value` (the type's zero), `endian` (`"little"`, `"big"` or None, as the `bytes` codec
        takes it) and `trailing` (the length of a trailing axis of bytes the type is presented
        with, or None). None where the array has no stored type; ValueError where the convention
        presents none of it (a structure with a member of bytes, say)."""
        presented = self._core.presented_type(array)
        return None if presented is None else _json.loads(presented)

    def units(self, array: int) -> list[Unit]:
        """The units the source holds of the stored array at position `array` of
        `stored_arrays().arrays`, in the chunk map's order: its rows, without an Arrow reader."""
        return [Unit(tuple(c), e, m, r, None if rs is None else tuple(rs), chain, skips)
                for c, e, m, r, rs, chain, skips in self._core.units(array)]

    def chunk_map(self) -> _core.ChunkMap:
        """The chunk map, a row for each unit the source holds (spec/stored-array.md §4
        <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#4-the-chunk-map>): an object
        of the Arrow PyCapsule interface, which pyarrow, polars or nanoarrow read."""
        return self._core.chunk_map()

    def manifest(self) -> _core.ChunkMap:
        """The manifest (spec/stored-array.md §4.3
        <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#43-the-manifest>): the chunk
        map resolved into the sources' terms, a row for each unit, which array it is of, where in the
        array it lies, the codecs that decode it and its bytes, as ranges of objects; an object of the
        Arrow PyCapsule interface, which pyarrow, polars (`pl.DataFrame`) or DuckDB read.
        `BudgetExceeded` (refkv.errors) past its budget, the limit `manifest` that the caller raises
        (`limits=`), and `Rejected` for a recipe past 2^64 bytes or of more runs than a reference
        payload holds."""
        try:
            return self._core.manifest()
        except _core.Rejected as e:
            raise rejection(e) from None

    def arrays(self) -> _core.ChunkMap:
        """The arrays table (spec/stored-array.md §4.4
        <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#44-the-arrays-table>): the
        manifest's companion, a row for each stored array, units or none, with its shape, its axes in
        the source's order, its grid, its fill value resolved (a value, or a place as a range of an
        object), its element size, its stored type, and the key of its object and its name in the
        source's terms beside its path; it joins to the manifest on (`path`, `array_index`). An
        object of the Arrow PyCapsule interface, which pyarrow, polars (`pl.DataFrame`) or DuckDB
        read. `BudgetExceeded` (refkv.errors) past its budget, the limit `arrays` that the caller
        raises (`limits=`)."""
        try:
            return self._core.arrays()
        except _core.Rejected as e:
            raise rejection(e) from None

    def at(self, path: str) -> int | None:
        """The index of the element at `path`, or None."""
        if self._paths is None:
            self._paths = {self._core.path(i): i for i in range(len(self._core))}
        return self._paths.get(path)

    def index(self, path: str) -> int:
        """The index of the element at `path`; KeyError for a path the IR has no element at."""
        i = self.at(path)
        if i is None:
            raise KeyError(f"no element at {path!r} in the IR")
        return i


def sniff(head: bytes) -> str | None:
    """The IR format a file's first bytes (up to 65,600 of them) give, if any: the Rust core's
    `Format::sniff`, which tests each file profile's signature in the registry's `sniff` order
    (spec/zarrify.md §1.2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>)."""
    return _core.sniff(head)


@dataclasses.dataclass(frozen=True)
class Unit:
    """A unit of a stored array, a row of the chunk map (spec/stored-array.md §4.2
    <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#42-rows>): its coordinates in
    storage order; the IR element that holds its bytes (its recipe gives them); `member`, where
    that element is in a run's subtree, the position of the run's member the unit is in (not a
    data member, which `Parsed.span` and `Parsed.reference` take); `range`,
    where the unit is part of the element, its (offset, length) within the element's own bytes;
    or, where no element holds it, its `ranges`, each (object key, or None for the parsed source;
    offset; length); the chain it is encoded with, None for its array's first; and the codecs of
    the chain it skips, as a bit mask. `member`, `range`, `chain` and `skips` are None where they
    do not apply. `Parsed.unit` gives its bytes."""

    coords: tuple[int, ...]
    element: int | None
    member: int | None
    range: tuple[int, int] | None
    ranges: tuple[tuple[str | None, int, int], ...] | None
    chain: int | None
    skips: int | None
