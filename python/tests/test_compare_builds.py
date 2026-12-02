"""tools/compare_builds.py and the dumps it compares (tools/build_dump.py): what fails a run, and which
differences are expected. `just compare-builds` runs them on two builds, which no test does."""

import json
import sys
from pathlib import Path

import compare_builds
import pytest
from compare_builds import Difference, Rule, compare, differences, dumps, rules

RULE = """[[expected]]
field = "forms.geometry"
change = "removed"
inputs = ["czi"]
why = "the arrays state it"
"""
WROTE = {"read": {"": {"profile": "czi"}}, "plain": {"": {"summary": 1}}}
REJECTED = {"read": {"": {"rejected": "no"}}}


def test_the_differences_of_two_dumps():
    """A section one has, a key one has, a member one has, and a value that JSON writes otherwise
    (`1` and `true`, `0.0` and `-0.0`, an object's order), and the order of a key's members, though
    another differs, named by their field; a NaN is the same."""
    was = {"a": {"x": {"m": 1, "n": 0.0, "o": {"p": 1, "q": 2}, "r": 1}, "y": {"m": 1}}, "b": {"": {"m": 1}},
           "e": {"x": {"m": float("nan")}}, "f": {"x": {"m": 1, "n": 1, "o": 1}}}
    now = {"a": {"x": {"m": True, "n": -0.0, "o": {"q": 2, "p": 1}, "s": 1}, "z": {"m": 1}}, "c": {"": {"m": 1}},
           "e": {"x": {"m": float("nan")}}, "f": {"x": {"n": 1, "m": 1}}}
    assert [(d.field, d.change, d.key) for d in differences(was, now)] == [
        ("a.m", "changed", "x"), ("a.n", "changed", "x"), ("a.o", "changed", "x"), ("a.r", "removed", "x"),
        ("a.s", "added", "x"), ("a", "removed", "y"), ("a", "added", "z"), ("b", "removed", ""),
        ("f.o", "removed", "x"), ("f order", "changed", "x"), ("c", "added", "")]


def run(tmp_path: Path, base: list, here: list, *, expected: list[Rule] | None = None,
        names: tuple[str, ...] = ("czi/a.czi", "mutants/czi/b.czi")) -> list[str]:
    """What fails a run of one process whose dumps of `names` are `base` and `here`."""
    for side, lines in (("base", base), ("here", here)):
        (tmp_path / side).mkdir(exist_ok=True)
        (tmp_path / side / "0").write_text("".join(json.dumps(x) + "\n" for x in lines))
    return compare([(n, n, None) for n in names], tmp_path / "base", tmp_path / "here", 1, expected or [])[0]


def test_half_a_line_is_no_dump(tmp_path):
    """What a process that was ended while it wrote leaves."""
    run(tmp_path, lines(WROTE, WROTE), lines(WROTE, WROTE))
    half = (tmp_path / "here" / "0").read_text()[:-5]
    (tmp_path / "here" / "0").write_text(half)
    failed, _ = compare([(n, n, None) for n in ("czi/a.czi", "mutants/czi/b.czi")], tmp_path / "base",
                        tmp_path / "here", 1, [])
    assert "czi: 2 inputs, but 2 dumps of the base and 1 here" in failed


def lines(*dumps_: dict) -> list:
    return [[n, d] for n, d in zip(("czi/a.czi", "mutants/czi/b.czi"), dumps_, strict=False)]


@pytest.mark.parametrize(("base", "here", "failure"), [
    (lines(WROTE, REJECTED), lines(WROTE, REJECTED), None),
    (lines(WROTE, WROTE), lines(WROTE, REJECTED), "unexpected, 1: czi: read.rejected added"),
    (lines(WROTE, WROTE), lines(WROTE), "czi: 2 inputs, but 2 dumps of the base and 1 here"),
    (lines(WROTE), lines(WROTE), "czi: 2 inputs, but 1 dumps of the base and 1 here"),
    (lines(REJECTED, REJECTED), lines(REJECTED, REJECTED), "czi: a build writes no input's output"),
    (lines(WROTE, WROTE), [["czi/other.czi", WROTE]], "here: where the dump of czi/a.czi belongs is czi/other.czi"),
], ids=["the same", "a rejection here", "one skipped here", "one skipped in both", "every input rejected in both",
        "another input"])
def test_what_fails_a_run(tmp_path, base, here, failure):
    failed = run(tmp_path, base, here)
    assert failed == [] if failure is None else failure in failed


def test_the_expected_differences(tmp_path):
    """A rule covers its field's change in its inputs, by their directory or by name, and its mutants; one
    that covers nothing fails the run."""
    (tmp_path / "expected.toml").write_text(RULE)
    (rule,) = rules(tmp_path / "expected.toml")
    gone = Difference("forms.geometry", "removed", "data", {}, None)
    assert [rule.covers(n, gone) for n in ("czi/a.czi", "mutants/czi/b.czi", "nd2/a.nd2")] == [True, True, False]
    assert Rule("forms.geometry", "removed", ["nd2/a.nd2"], "why").covers("nd2/a.nd2", gone)
    assert not rule.covers("czi/a.czi", Difference("forms.codec", "removed", "data", {}, None))
    assert not rule.covers("czi/a.czi", Difference("forms.geometry", "changed", "data", {}, {}))
    was = {**WROTE, "forms": {"data": {"geometry": 1, "recipe": 2}}}
    now = {**WROTE, "forms": {"data": {"recipe": 2}}}
    assert run(tmp_path, lines(was, was), lines(now, now), expected=[rule]) == []
    assert rule.count["czi"] == 2 + 2  # and the two asked above
    (tmp_path / "expected.toml").write_text(RULE.replace('["czi"]', '["czi", "nd2"]'))
    assert run(tmp_path, lines(was, was), lines(now, now), expected=rules(tmp_path / "expected.toml")) == [
        "expected, but did not occur: forms.geometry removed of nd2"]


@pytest.mark.parametrize("text", [
    RULE.replace('"the arrays state it"', '" "'), RULE.replace('change = "removed"\n', ""),
    RULE.replace('"removed"', '"gone"'), RULE.replace('["czi"]', '"czi"'), RULE + "[other]\n", "",
], ids=["no reason", "a member missing", "another change", "inputs not a list", "another table", "no rule"])
def test_expected_differences_not_in_their_form(tmp_path, text):
    (tmp_path / "expected.toml").write_text(text)
    with pytest.raises(ValueError, match="expected"):
        rules(tmp_path / "expected.toml")


def dumped(tmp_path: Path, monkeypatch, body: str, timeout: float = 60) -> list[str]:
    """What goes wrong in a build's processes that run `body`."""
    (tmp_path / "dump.py").write_text(body)
    monkeypatch.setattr(compare_builds, "DUMP", tmp_path / "dump.py")
    return dumps(Path(sys.executable), tmp_path / "build", tmp_path, tmp_path / "out", 1, timeout)


@pytest.mark.parametrize(("body", "timeout", "problem"), [
    ("print({here!r})", 60, None),
    ("print({here!r}); raise KeyError('x')", 60, "a process ended with status 1"),
    ("import time; print({here!r}, flush=True); time.sleep(60)", 1, "a process ended with status"),
    ("print('/elsewhere/refkv/__init__.py')", 60, "its refkv is /elsewhere"),
    ("", 60, "its refkv is nowhere"),
], ids=["a build's", "an exception", "too long", "another build's refkv", "nothing"])
def test_a_builds_processes(tmp_path, monkeypatch, body, timeout, problem):
    found = dumped(tmp_path, monkeypatch, body.format(here=str(tmp_path / "build" / "refkv.py")), timeout)
    assert found == [] if problem is None else any(p.startswith(problem) for p in found)
