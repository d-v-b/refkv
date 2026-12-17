"""refkv's JSON text at any depth (python/src/refkv/_json.py): `loads`, `dumps` and `copy` give
what `json.loads`, `json.dumps` and `json.loads(json.dumps(v))` give, for values json reads and
writes and for values nested past them, with json's errors; `rebuild` and `equal` make and compare
values as nested calls do; and the host's walks of a value read as deep as it nests."""

import json
import math

import pytest

from refkv import _json
from refkv.formats.hdf5.hooks import zarr_document
from refkv.ir.stored import ArrayType, IntType, read_type
from refkv.layouts.hierarchy import _consolidated, _item_size, _strict, _v2_item_size
from refkv.layouts.virtualizarr._common import _nonfinite
from refkv.routines.coding import hdf5_value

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


def test_rebuilds_and_compares_as_nested_calls_do_at_any_depth():
    """`rebuild` makes what a nested call per level makes, and `equal` compares as `==` does, for
    values json reads and for values nested past them."""
    def step(v: object, scale: int) -> _json.Step:
        if isinstance(v, list):
            return list, [(x, scale) for x in v]
        if isinstance(v, dict):
            return dict, [(k, x, scale + 1) for k, x in v.items()]
        return None, v * scale if isinstance(v, int) and not isinstance(v, bool) else v

    def nested(v: object, scale: int) -> object:
        if isinstance(v, list):
            return [nested(x, scale) for x in v]
        if isinstance(v, dict):
            return {k: nested(x, scale + 1) for k, x in v.items()}
        return v * scale if isinstance(v, int) and not isinstance(v, bool) else v

    shallow = {"a": [1, 2, {"b": 3, "c": [True, None, "s", 2.5]}], "d": {}}
    assert _json.rebuild(shallow, 1, step) == nested(shallow, 1) == {"a": [2, 4, {"b": 9, "c": [True, None, "s", 2.5]}],
                                                                     "d": {}}
    deep = json.loads(json.dumps(shallow))
    for _ in range(DEEP):
        deep = [deep]
    made = _json.rebuild(deep, 1, step)
    assert _json.dumps(made) == "[" * DEEP + json.dumps(nested(shallow, 1)) + "]" * DEEP
    values = [1, 1.0, True, "1", None, [1], [1, 2], (1,), {"a": 1}, {"a": 1, "b": 2}, {"b": 2, "a": 1}, {"a": [1]}]
    for a in values:
        for b in values:
            assert _json.equal(a, b) == (a == b), (a, b)
    assert _json.equal(deep, _json.copy(deep))
    assert not _json.equal(deep, [deep])
    # a NaN is a NaN, of one object or two (`==` sees two NaNs as unequal)
    assert _json.equal({"a": [float("nan")]}, {"a": [float("nan")]})
    assert not _json.equal([float("nan")], [1.0])


# levels past the interpreter's recursion limit, for the readers that walk a value a level at a time
PAST = 3_000


def wrapped(inner: object, n: int = PAST) -> object:
    """`inner` in `n` arrays."""
    for _ in range(n):
        inner = [inner]
    return inner


def unwrapped(v: object, n: int = PAST) -> object:
    """What `n` arrays around it hold."""
    for _ in range(n):
        assert isinstance(v, list)
        assert len(v) == 1
        v = v[0]
    return v


def test_values_and_types_nested_past_the_recursion_limit_are_read():
    """The host's walks of an attribute's value, a document and a data type read as deep as they
    nest: an HDF5 attribute's floats decoded, non-finite numbers written, a document parsed strictly
    and compared with its consolidated copy, an element's size summed and a stored type read."""

    floats = {"class": "float", "size": 8}
    attributes = {"x": wrapped("NaN"), "refkv_zarrified": {"hdf5": {"attributes": {"x": floats}}}}
    document = json.dumps({"zarr_format": 3, "attributes": attributes}).encode()
    x = unwrapped(_json.loads(zarr_document(document))["attributes"]["x"])
    assert isinstance(x, float)
    assert math.isnan(x)
    assert unwrapped(hdf5_value(wrapped("Infinity"), floats)) == math.inf
    assert unwrapped(_nonfinite(wrapped(-math.inf), False)) == "-Infinity"
    text = "[" * PAST + '{"a": 1, "b": "\\u00e9"}' + "]" * PAST
    assert unwrapped(_strict(text.encode())) == {"a": 1, "b": "é"}
    deep = "[" * DEEP + '{"a": 1}' + "]" * DEEP
    zattrs = {"a": _strict(deep.encode())}
    consolidated = {"metadata": {".zattrs": {"a": _strict(deep.encode())}}}
    assert _consolidated(".zmetadata", consolidated, {".zattrs": zattrs}) == []
    consolidated["metadata"][".zattrs"]["a"] = _strict(deep.replace('"a": 1', '"a": 2').encode())
    assert [p.code for p in _consolidated(".zmetadata", consolidated, {".zattrs": zattrs})] == ["consolidated"]
    struct = "uint16"
    for _ in range(PAST):
        struct = {"name": "struct", "configuration": {"fields": [{"name": "a", "data_type": struct},
                                                                 {"name": "b", "data_type": "uint8"}]}}
    assert _item_size(struct) == 2 + PAST
    v2 = "<u2"
    for _ in range(PAST):
        v2 = [["a", v2], ["b", "|u1"]]
    assert _v2_item_size(v2) == 2 + PAST
    t: dict = {"kind": "int", "bits": 8, "signed": False, "order": None}
    for _ in range(PAST):
        t = {"kind": "array", "shape": [2], "of": t}
    read = read_type(t)
    for _ in range(PAST):
        assert isinstance(read, ArrayType)
        assert read.shape == (2,)
        read = read.of
    assert read == IntType(8, False, None)


def test_a_strict_document_nested_past_the_recursion_limit_with_a_member_twice_is_refused():
    with pytest.raises(ValueError, match="an object holds a member twice: 'a'"):
        _strict(("[" * PAST + '{"b": {"a": 1}, "a": 1, "c": "\\"a\\"", "a": 2}' + "]" * PAST).encode())


def test_a_strict_document_nested_past_the_recursion_limit_with_nan_is_refused():
    with pytest.raises(ValueError, match="NaN"):
        _strict(("[" * PAST + "NaN" + "]" * PAST).encode())
