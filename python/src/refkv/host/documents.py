"""The strict JSON reader of a store's metadata documents (spec/zarrify.md §1.6
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>), its limits, and
the readings of its numbers.
"""

from __future__ import annotations

import json
import re
from collections.abc import Mapping
from typing import NoReturn

from refkv import _core
from refkv._narrow import JSON
from refkv.errors import BudgetExceeded, Rejected, rejection

MAX_SAFE = 2**53 - 1
MAX_DOCUMENT = 1 << 24
MAX_DEPTH = 256


def _bad_constant(name: str) -> NoReturn:
    raise Rejected(f"JSON literal {name} is not allowed")


def _float(s: str) -> float:
    v = float(s)
    if v in (float("inf"), float("-inf")):
        raise Rejected(f"JSON number {s[:40]} is not finite in binary64")
    return v


def _int(s: str) -> int:
    """An integer literal, kept exact (formats/n5/spec.md, zarr2, ome-zarr: copied values keep
    every digit), and rejected when its binary64 value is infinite (§1.6
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>)."""
    try:
        v = int(s)
    except ValueError:  # more digits than Python converts: far beyond binary64
        raise Rejected("JSON number is not finite in binary64") from None
    if not -MAX_SAFE <= v <= MAX_SAFE:
        try:
            float(v)
        except OverflowError:
            raise Rejected("JSON number is not finite in binary64") from None
    return v


_TOKENS = re.compile(r'"(?:[^"\\]|\\.)*"|[\[\]{}]', re.DOTALL)

def too_long(n: int, limits: Mapping[str, int] | None = None, key: str | None = None) -> BudgetExceeded | None:
    """The refusal of a document of `n` bytes past the limit `json_bytes` (`limits`' value, else
    MAX_DOCUMENT; spec/zarrify.md §1.10
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>), `key` naming it; None
    within it."""
    most = (limits or {}).get("json_bytes", MAX_DOCUMENT)
    if n <= most:
        return None
    what = f"{key}: JSON document of {n} bytes exceeds {most}" if key else f"JSON document of {n} bytes exceeds {most}"
    return BudgetExceeded(f'budget: {what} (limit "json_bytes")', limit="json_bytes")


def parse_json(data: bytes, limits: Mapping[str, int] | None = None) -> JSON:
    """A metadata document by §1.6
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>, or Rejected: past
    the limits `json_bytes` or `json_depth` (`limits`' values, else the defaults) as
    `BudgetExceeded`, naming the limit. A document nested past the default depth, which only a
    raised `json_depth` lets through, is read by the Rust core's reader (`refkv._core.parse_json`),
    whose values are those `json.loads` gives here and whose depth is the limit's alone; it words
    its rejections of malformed JSON in its own way."""
    if (e := too_long(len(data), limits)) is not None:
        raise e
    if data.startswith(b"\xef\xbb\xbf"):
        raise Rejected("JSON document starts with a byte order mark")
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        raise Rejected("JSON document is not UTF-8") from None
    depth = deepest = 0
    for m in _TOKENS.finditer(text):
        t = m.group()
        if t in "[{":
            depth += 1
            deepest = max(deepest, depth)
        elif t in "]}":
            depth -= 1
    most = (limits or {}).get("json_depth", MAX_DEPTH)
    if deepest > most:
        raise BudgetExceeded(f'budget: JSON nests more than {most} deep (limit "json_depth")', limit="json_depth")
    if deepest > MAX_DEPTH:
        # nested past the default, within a raised `json_depth`: read by the core's reader, to the
        # same values, at any depth the limit allows
        try:
            return _core.parse_json(data)
        except _core.Rejected as e:
            raise rejection(e) from None
    try:
        return json.loads(text, parse_constant=_bad_constant, parse_float=_float, parse_int=_int)
    except json.JSONDecodeError as e:
        raise Rejected(f"invalid JSON: {e}") from None


def as_int(v: JSON, lo: int = -MAX_SAFE, hi: int = MAX_SAFE) -> int | None:
    """`v` as an integer of §1.6
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents> within [lo, hi],
    or None."""
    if isinstance(v, bool):
        return None
    if isinstance(v, float):
        if not v.is_integer():
            return None
        v = int(v)
    if not isinstance(v, int) or not -MAX_SAFE <= v <= MAX_SAFE:
        return None
    return v if lo <= v <= hi else None


def is_number(v: JSON) -> bool:
    return isinstance(v, (int, float)) and not isinstance(v, bool)


def num(v: JSON) -> JSON:
    """A number as the layout reads it (§1.6
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>): its binary64
    value. Integers beyond
    2^53 − 1 are parsed exactly, so that copied values keep their digits; this is
    the value the layout's checks and arithmetic use."""
    return float(v) if isinstance(v, int) and not isinstance(v, bool) and not -MAX_SAFE <= v <= MAX_SAFE else v
