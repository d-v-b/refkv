"""refkv's JSON text at any depth (python/src/refkv/_json.py): `loads`, `dumps` and `copy` give
what `json.loads`, `json.dumps` and `json.loads(json.dumps(v))` give, for values json reads and
writes and for values nested past them, with json's errors."""

import json
import math

import pytest

from refkv import _json

DEEP = 20_000  # levels of nesting past what json reads and writes in nested calls

SHALLOW = [
    {"a": [1, 2.5, None, True, 'é\ud800\n"', 10**30, -0.0, math.nan, math.inf], 1: "x", 2.5: (), None: {},
     False: 0, "1": "the last of two", "b": {"c": [[], {}]}},
    [[[]], {}, "s", -1e-300],
    "s",
    3,
    None,
]
# the separators and ensure_ascii of each way of writing
WRITES: list[tuple[tuple[str, str] | None, bool]] = [
    (None, True), ((",", ":"), True), (None, False), ((",", ":"), False)]


def deep_value(inner: object) -> object:
    """`inner` in a tuple in an object of the key 1, `DEEP` levels each."""
    v = inner
    for _ in range(DEEP):
        v = {1: (v,)}
    return v


def deep_text(inner: str, colon: str = ": ") -> str:
    """The text of `deep_value`, `inner` the innermost value's."""
    return f'{{"1"{colon}[' * DEEP + inner + "]}" * DEEP


def test_reads_writes_and_copies_as_json_at_any_depth():
    for v in SHALLOW:
        text = json.dumps(v)
        assert repr(_json.loads(text)) == repr(json.loads(text))
        assert repr(_json.loads(text.encode())) == repr(json.loads(text))
        for separators, ascii_ in WRITES:
            assert (_json.dumps(v, separators=separators, ensure_ascii=ascii_)
                    == json.dumps(v, separators=separators, ensure_ascii=ascii_))
        assert repr(_json.copy(v)) == repr(json.loads(json.dumps(v)))
        if isinstance(v, (dict, list)):
            for separators, ascii_ in WRITES:
                inner = json.dumps(v, separators=separators, ensure_ascii=ascii_)
                written = _json.dumps(deep_value(v), separators=separators, ensure_ascii=ascii_)
                assert written == deep_text(inner, (separators or (", ", ": "))[1])
            copied = _json.copy(deep_value(v))
            for _ in range(DEEP):
                assert type(copied) is dict
                assert list(copied) == ["1"]
                assert type(copied["1"]) is list
                assert len(copied["1"]) == 1
                copied = copied["1"][0]
            assert repr(copied) == repr(json.loads(json.dumps(v)))
    text = deep_text('[1, "\\ud800", 9007199254740993, 1.5, true, null, {"a": 1, "b": 2, "a": 3}]')
    read = _json.loads(text)
    assert _json.dumps(read) == deep_text('[1, "\\ud800", 9007199254740993, 1.5, true, null, {"a": 3, "b": 2}]')
    assert _json.dumps(_json.loads(text.encode())) == _json.dumps(read)
    shared = [1]
    assert _json.dumps(deep_value({"x": shared, "y": shared})) == deep_text('{"x": [1], "y": [1]}')


def test_deep_is_past_what_json_reads_here():
    """The deep cases test the fallback only where `json` cannot read `DEEP` levels of them."""
    try:
        json.loads(deep_text("[]"))
    except RecursionError:
        return
    pytest.skip("json reads the deep cases on this interpreter: they do not reach the fallback")


def test_loads_refuses_text_that_is_not_json():
    with pytest.raises(ValueError, match="invalid JSON"):
        _json.loads("[" * DEEP + "]" * (DEEP - 1))


def test_dumps_refuses_a_key_json_has_no_form_of():
    with pytest.raises(TypeError, match="keys must be str, int, float, bool or None, not tuple"):
        _json.dumps(deep_value({(1,): 1}))


def test_dumps_refuses_a_value_that_holds_itself():
    held: list[object] = []
    held.append(deep_value(held))
    with pytest.raises(ValueError, match="Circular reference detected"):
        _json.dumps(held)


def test_dumps_refuses_a_number_not_finite_where_nan_is_not_allowed():
    with pytest.raises(ValueError, match="Out of range float values are not JSON compliant"):
        _json.dumps(deep_value([math.nan]), allow_nan=False)


def test_copy_refuses_a_value_that_holds_itself():
    held: list[object] = []
    held.append(deep_value(held))
    with pytest.raises(ValueError, match="Circular reference detected"):
        _json.copy(held)
