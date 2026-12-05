"""A file's IR with its stored arrays, for the tests that compare the descriptions with a reference
reader (spec/stored-array.md <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md>), read
with `refkv.build.read`: where a unit or a place lies is what `Parsed.unit` and `Parsed.place` say."""

import functools
import json
from dataclasses import dataclass
from functools import cache
from pathlib import Path

import jsonschema
import paths
import pytest
from outputs import zarrified

from refkv.build import Chunking, Parsed, Ref, read
from refkv.ir import Ir, Kind, Unit
from refkv.ir.output import Output
from refkv.ir.stored import ElementPlace, Place, Stored

pa = pytest.importorskip("pyarrow")

SCHEMA = json.loads((paths.SPEC / "stored-array.json").read_text())


def as_unit(row: dict) -> Unit:
    """A row of the chunk map, as pyarrow reads it, as the `Unit` `Ir.units` gives for it."""
    r, rs = row["range"], row["ranges"]
    return Unit(tuple(row["coords"]), row["element"], row["member"], None if r is None else (r["offset"], r["length"]),
                None if rs is None else tuple((x["object"], x["offset"], x["length"]) for x in rs),
                row["chain"], row["skips"])


@dataclass(frozen=True)
class Described:
    """A file's IR, its stored arrays, its chunk map's rows by array, its objects' bytes by key
    (a file IR's one object under the key None), the input as `read` read it, closed, and each
    object's key by its element, as the IR gives its objects' keys (none in a file's IR); and, once
    asked for, the output its profile wrote of it (`out`)."""

    ir: Ir
    stored: Stored
    rows: dict[int, list[dict]]
    objects: dict[str | None, bytes]
    parsed: Parsed
    keys: dict[int, str]
    path: Path
    chunking: Chunking | None

    @functools.cached_property
    def out(self) -> Output:
        """The built-in output of the input, which a second parse makes (`refkv.build.project`'s
        `Projected` gives no run summary yet, which the tests compare)."""
        _, out = zarrified(str(self.path), scope=None if self.path.is_dir() else str(self.path.parent),
                           chunking=self.chunking)
        return out

    def key(self, element: int) -> str | None:
        """The key of the object `element` is in: None in a file's IR, or for an element of a store's
        IR in no object."""
        try:
            return self.parsed.key_of(self.parsed.source_of(element))
        except ValueError as e:
            # an object the run did not list is an error, not an element in no object
            if "is in no object" not in str(e):
                raise
            return None

    def _held(self, ref: Ref) -> tuple[str | None, int, int]:
        return self.parsed.key_of(ref.source), ref.offset, ref.length

    def at(self, element: int, within: tuple[int, int] | None = None) -> tuple[str | None, int, int]:
        """(object key, offset, length) of an element's extent, or of a range of it."""
        return self._held(self.parsed.place(ElementPlace(element, None, within)))

    def place(self, p: Place) -> bytes:
        """The bytes at a place."""
        return self.held(self._held(self.parsed.place(p)))

    def held(self, at: tuple[str | None, int, int]) -> bytes:
        """The bytes of (object key, offset, length)."""
        key, start, length = at
        return self.objects[key][start:start + length]

    def parts(self, row: dict) -> list[tuple[str | None, int, int]]:
        """A row's unit: the ranges of objects that, joined, are its stored bytes."""
        value = self.parsed.unit(as_unit(row))
        assert all(isinstance(p, Ref) for p in value.parts), f"a unit of bytes no object holds: {value}"
        return [self._held(p) for p in value.parts if isinstance(p, Ref)]

    def unit(self, row: dict) -> bytes:
        return b"".join(self.held(at) for at in self.parts(row))


def object_keys(ir: Ir) -> dict[int, str]:
    """Each object's key by its element, as the IR lists its objects' keys, in their elements'
    order; none in a file's IR. A store's directories are elements above its objects, so a key
    is its object's path, but where a name needs quoting."""
    bases = ir.object_bases()
    elements = [i for i in range(len(ir)) if ir.kind(i) == Kind.OBJECT] if bases else []
    return {i: key for i, (key, _, _) in zip(elements, bases, strict=True)}


@cache
def described(path: Path, chunking: Chunking | None = None, limits: tuple[tuple[str, int], ...] = ()) -> Described:
    """The IR of the file at `path`, read with the files beside it or below its directory that it
    names (an external file, an external link's target, a detached data file), or of the store at
    the directory `path`, its descriptions' document checked against the schema; its output cut as
    `chunking` says (default: the convention's), and read with the budget's `limits`, (name, value)
    pairs (default: refkv's)."""
    store = path.is_dir()
    with read(path, scope=None if store else str(path.parent), chunking=chunking,
              limits=dict(limits) or None) as parsed:
        ir = parsed.ir
        stored = ir.stored_arrays()
        rows: dict[int, list[dict]] = {}
        for r in pa.record_batch(ir.chunk_map()).to_pylist():
            rows.setdefault(r["array"], []).append(r)
        keys = object_keys(ir)
        sources = [parsed.key_of(k) for k in range(len(parsed.sources))]
    jsonschema.validate(json.loads(ir.stored_arrays_json()), SCHEMA)
    # a store's keys are relative to its directory, and those of a file's siblings to the file's
    base = path if store else path.parent
    objects: dict[str | None, bytes] = {k: (base / k).read_bytes() if k is not None else path.read_bytes()
                                        for k in sources}
    return Described(ir, stored, rows, objects, parsed, keys, path, chunking)
