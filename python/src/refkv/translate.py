"""What exports to other reference formats share (experimental): a reference store's values
flattened to bytes or one range of one URL, and the error an export raises for every value its
target cannot hold.

An export translates references to references. It never reads the bytes a reference names; it
copies the bytes the store holds itself (bytes values, literal ranges, `data` sources, and `key`
sources, each a slice of its key's bytes, checked against its CRC-32C), or, with `copy_below`,
refers to where they are, which a store in memory cannot say. A value no target range can hold (a
concatenation of ranges of different places, a slice past its source's end), and a pin or
checksum the target has no form for, are errors unless the caller drops them (`drop`). The store's
hidden keys (`__vz__/...`), which it does not present, are not exported.
"""

from __future__ import annotations

import itertools
from collections.abc import Iterable, Mapping
from dataclasses import dataclass

from refkv.pb import Concat, Range, Source
from refkv.policy import crc32c
from refkv.refstore import ReferenceStore
from refkv.uri import resolve as resolve_reference
from refkv.vzip.names import RESERVED_PREFIX

PINS = ("size", "etag", "modified_not_after", "crc32c")
"""The names `drop` takes: a source's pins (spec §5.1
<https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#51-pins>), and a range's CRC-32C (spec §4.2 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>)."""


@dataclass(frozen=True, slots=True)
class Located:
    """Bytes [offset, offset + length) of the object at `url`, and what checks them: the pins of
    its source and the CRC-32C of each range it was made of."""

    url: str
    offset: int
    length: int
    source: Source
    crc32c: tuple[int, ...] = ()

    def checks(self) -> set[str]:
        """The names of the pins and checksums on this range (of `PINS`)."""
        found = {p for p in ("size", "etag", "modified_not_after") if getattr(self.source, p) is not None}
        return found | ({"crc32c"} if self.crc32c else set())


Flat = bytes | Located


class UntranslatableError(ValueError):
    """Values of a store that `target` cannot hold, by key, each with why: raised once for all of
    them. `problems` maps each key to its reason."""

    def __init__(self, target: str, problems: Mapping[str, str]) -> None:
        self.target = target
        self.problems = dict(problems)
        shown = sorted(self.problems.items())[:20]
        more = len(self.problems) - len(shown)
        lines = [f"  {k}: {why}" for k, why in shown] + ([f"  ... and {more} more"] if more > 0 else [])
        super().__init__(f"{len(self.problems)} values have no {target} form:\n" + "\n".join(lines))


def check_drop(drop: Iterable[str]) -> frozenset[str]:
    """`drop` as a set, refusing a name not of `PINS`."""
    if isinstance(drop, str):
        raise TypeError("drop is an iterable of names, not one string")
    given = frozenset(drop)
    if unknown := given - set(PINS):
        raise ValueError(f"drop takes {', '.join(PINS)}, not {', '.join(sorted(unknown))}")
    return given


def flatten(store: ReferenceStore, exclude: Iterable[str] = ()) -> tuple[dict[str, Flat], dict[str, str]]:
    """Each value `store` presents as bytes or as one `Located` range, and the keys of those that
    are neither, with why. A literal range, a `data` source and a `key` source are bytes the store
    holds, and a concatenation is one value when its parts are all bytes, or ranges of one object
    that follow each other. Keys under a prefix of `exclude` (`"refkv_source/"`) are left out, as
    the caller asks: a target may have no place for them."""
    if isinstance(exclude, str):
        raise TypeError("exclude is an iterable of key prefixes, not one string")
    prefixes = (*exclude, RESERVED_PREFIX)
    flat: dict[str, Flat] = {}
    problems: dict[str, str] = {}
    for key, value in store.mapping.items():
        if key.startswith(prefixes):
            continue
        try:
            flat[key] = _value(store, value)
        except _NoFormError as e:
            problems[key] = str(e)
    return flat, problems


class _NoFormError(Exception):
    pass


def _value(store: ReferenceStore, value: bytes | Range | Concat) -> Flat:
    if isinstance(value, bytes):
        return value
    if isinstance(value, Range):
        return _range(store, value)
    # parts of no bytes add nothing to a value
    pieces = [p for p in (_range(store, r) for r in value.parts) if not (isinstance(p, bytes) and not p)]
    if all(isinstance(p, bytes) for p in pieces):
        return b"".join(p for p in pieces if isinstance(p, bytes))
    if len(pieces) == 1:
        return pieces[0]
    located = [p for p in pieces if isinstance(p, Located)]
    if len(located) != len(pieces):
        raise _NoFormError(f"a concatenation of {len(pieces)} ranges, some held bytes and some referenced")
    for a, b in itertools.pairwise(located):
        if b.source != a.source or b.url != a.url or b.offset != a.offset + a.length:
            raise _NoFormError(f"a concatenation of {len(pieces)} ranges that are not one range of one object")
    first = located[0]
    return Located(first.url, first.offset, sum(p.length for p in located), first.source,
                   tuple(c for p in located for c in p.crc32c))


def _range(store: ReferenceStore, r: Range) -> Flat:
    if r.data is not None:
        return r.data
    s = store.sources[r.source]
    if s.data is not None or s.key is not None:  # bytes the store holds: a slice of them, checked
        whole = s.data if s.data is not None else store.mapping.get(s.key or "")
        if not isinstance(whole, bytes):  # a key source names a bytes value (spec §5 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table>)
            raise _NoFormError(f"a key source of {'no key' if whole is None else 'a reference'} ({s.key!r})")
        if r.offset + r.length > len(whole):
            raise _NoFormError(f"a range [{r.offset}, {r.offset + r.length}) of a source of {len(whole)} bytes")
        data = whole[r.offset : r.offset + r.length]
        if r.crc32c is not None and crc32c(data) != r.crc32c:
            raise _NoFormError(f"a range whose CRC-32C {r.crc32c:#010x} its bytes do not have")
        return data
    if s.url is None:  # a Source has exactly one kind
        raise _NoFormError("a source of no kind")
    try:
        url = resolve_reference(store.url, s.url)
    except ValueError as e:
        raise _NoFormError(f"a source URL that does not resolve: {e}") from None
    return Located(url, r.offset, r.length, s, (r.crc32c,) if r.crc32c is not None else ())


def copied(key: str, data: bytes, copy_below: int | None, problems: dict[str, str]) -> bool:
    """Whether bytes the store holds are copied (`copy_below` None, or more than their size); a
    reference to them is a problem, since a store in memory has no place for them to be read from."""
    if copy_below is None or len(data) < copy_below:
        return True
    problems[key] = (f"{len(data)} bytes the store holds, which copy_below={copy_below} asks to refer to, "
                     "but they are at no address a reference can name")
    return False


def most_common_first(urls: Iterable[str]) -> list[str]:
    """Each distinct URL, the most used first (source 0 costs nothing on the wire)."""
    count: dict[str, int] = {}
    for u in urls:
        count[u] = count.get(u, 0) + 1
    return sorted(count, key=lambda u: -count[u])
