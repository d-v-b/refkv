"""JSON text refkv writes and reads back itself (a run's description, stored arrays, an output's
documents), at any depth: `loads`, `dumps` and `copy` give what `json.loads`, `json.dumps` and
`json.loads(json.dumps(v))` give, for a value nested as deep as a raised depth limit lets an input
be (spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>).
`json` reads and writes a level at a time in a nested call, within the interpreter's recursion
limit; past it, these read with the Rust core's reader (`refkv._core.parse_json`, the values
`json.loads` gives) and write and copy from a list of open levels. `rebuild` makes a value of
another a level at a time, and `equal` compares two so."""

from __future__ import annotations

import json
import math
from collections.abc import Callable, Iterator
from typing import Any

from refkv import _core

_PLAIN = (str, int, float, bool, type(None))


def loads(text: str | bytes) -> Any:  # noqa: ANN401 (json.loads's own type)
    """`json.loads(text)`, for refkv's own JSON text (UTF-8, every number finite) at any depth;
    ValueError for text that is not such JSON."""
    try:
        return json.loads(text)
    except RecursionError:
        pass
    try:
        return _core.parse_json(text.encode("utf-8") if isinstance(text, str) else text)
    except _core.Rejected as e:
        raise ValueError(f"invalid JSON: {e}") from None


def dumps(value: object, *, separators: tuple[str, str] | None = None, ensure_ascii: bool = True,
          allow_nan: bool = True) -> str:
    """`json.dumps(value, separators=..., ensure_ascii=..., allow_nan=...)` at any depth: the same
    text, and the same errors (TypeError for a value or key JSON has no form of, ValueError for a
    value that holds itself, or a number not finite where `allow_nan` is false)."""
    try:
        return json.dumps(value, separators=separators, ensure_ascii=ensure_ascii, allow_nan=allow_nan)
    except RecursionError:
        pass
    item, colon = separators or (", ", ": ")

    def scalar(v: object) -> str:
        return json.dumps(v, ensure_ascii=ensure_ascii, allow_nan=allow_nan)

    parts: list[str] = []
    # the arrays and objects being written, outermost first: what is left of each, its closing
    # bracket, its id (a value that holds itself is refused), and whether one item is written
    open_: list[tuple[Iterator[Any], str, int, list[bool]]] = []
    held: set[int] = set()

    def enter(v: object) -> None:
        if isinstance(v, (list, tuple, dict)):
            if id(v) in held:
                raise ValueError("Circular reference detected")
            held.add(id(v))
            is_object = isinstance(v, dict)
            parts.append("{" if is_object else "[")
            open_.append((_items(v), "}" if is_object else "]", id(v), [False]))
        else:
            parts.append(scalar(v))

    enter(value)
    while open_:
        items, close, ident, started = open_[-1]
        nxt: Any = next(items, _END)
        if nxt is _END:
            parts.append(close)
            held.discard(ident)
            open_.pop()
            continue
        if started[0]:
            parts.append(item)
        started[0] = True
        if close == "}":
            k, nxt = nxt
            parts.append(scalar(_key(k, allow_nan)) + colon)
        enter(nxt)
    return "".join(parts)


def copy(value: object) -> Any:  # noqa: ANN401 (json.loads's own type)
    """`json.loads(json.dumps(value))` at any depth: lists for arrays (a tuple too), dicts for
    objects with each key as `json.dumps` writes it, and each value read back."""
    try:
        return json.loads(json.dumps(value))
    except RecursionError:
        pass

    def scalar(v: object) -> object:
        return v if type(v) in _PLAIN else json.loads(json.dumps(v))

    if not isinstance(value, (list, tuple, dict)):
        return scalar(value)
    root: Any = {} if isinstance(value, dict) else []
    # the arrays and objects being copied, outermost first: what is left of each, its copy (filled
    # as it is read) and its id (a value that holds itself is refused)
    open_: list[tuple[Iterator[Any], Any, int]] = [(_items(value), root, id(value))]
    held = {id(value)}
    while open_:
        items, out, ident = open_[-1]
        nxt: Any = next(items, _END)
        if nxt is _END:
            held.discard(ident)
            open_.pop()
            continue
        k, v = (_key(nxt[0], True), nxt[1]) if isinstance(out, dict) else (None, nxt)
        if isinstance(v, (list, tuple, dict)):
            if id(v) in held:
                raise ValueError("Circular reference detected")
            held.add(id(v))
            inner: Any = {} if isinstance(v, dict) else []
            open_.append((_items(v), inner, id(v)))
            v = inner
        else:
            v = scalar(v)
        if k is None:
            out.append(v)
        else:
            out[k] = v  # a key written twice: the last value, in the first one's place, as json.loads
    return root


def rebuild(value: object, context: object, step: Callable[[Any, Any], Step]) -> Any:  # noqa: ANN401 (a JSON value)
    """A JSON value made from `value` a level at a time, at any depth: `step(v, context)` gives, for
    each value `v` with its `context`, `(None, made)`, what `v` is made into, or `(list, children)`
    or `(dict, members)`, a new array of each child `(child, its context)` made in turn, or a new
    object of each member `(key, child, its context)`."""
    made: list[Any] = []
    # the arrays and objects being made, outermost first: what is left of each, and its copy
    open_: list[tuple[Iterator[Any], Any]] = []

    def start(v: object, c: object, out: Any, key: object) -> None:  # noqa: ANN401 (a JSON value)
        kind, given = step(v, c)
        inner = given if kind is None else ({} if kind is dict else [])
        if isinstance(out, dict):
            out[key] = inner
        else:
            out.append(inner)
        if kind is not None:
            open_.append((iter(given), inner))

    start(value, context, made, None)
    while open_:
        items, out = open_[-1]
        nxt: Any = next(items, _END)
        if nxt is _END:
            open_.pop()
        elif isinstance(out, dict):
            start(nxt[1], nxt[2], out, nxt[0])
        else:
            start(nxt[0], nxt[1], out, None)
    return made[0]


Step = tuple[type | None, Any]


def equal(a: object, b: object) -> bool:
    """`a == b` for JSON values (lists, tuples, dicts and plain values), compared a level at a time,
    at any depth, a NaN equal to a NaN: two documents that each hold `NaN` there are alike, where
    `==` finds them so only when `json.loads` gave both the one object it gives every `NaN`."""
    pairs = [(a, b)]
    while pairs:
        x, y = pairs.pop()
        if isinstance(x, dict) and isinstance(y, dict):
            if x.keys() != y.keys():
                return False
            pairs.extend((x[k], y[k]) for k in x)
        elif isinstance(x, (list, tuple)) and isinstance(y, (list, tuple)):
            if type(x) is not type(y) or len(x) != len(y):
                return False
            pairs.extend(zip(x, y, strict=True))
        elif isinstance(x, (list, tuple, dict)) or isinstance(y, (list, tuple, dict)) or not _same(x, y):
            return False
    return True


def _same(x: object, y: object) -> bool:
    """Two plain JSON values alike: equal, or both NaN."""
    return x == y or (isinstance(x, float) and isinstance(y, float) and math.isnan(x) and math.isnan(y))


_END = object()


def _items(v: list[Any] | tuple[Any, ...] | dict[Any, Any]) -> Iterator[Any]:
    return iter(v.items()) if isinstance(v, dict) else iter(v)


def _key(k: object, allow_nan: bool) -> str:
    """An object's key as `json.dumps` writes it: a string as itself; a number, bool or None as
    its JSON."""
    if isinstance(k, str):
        return k
    if isinstance(k, (int, float)) or k is None:
        return json.dumps(k, allow_nan=allow_nan)
    raise TypeError(f"keys must be str, int, float, bool or None, not {type(k).__name__}")
