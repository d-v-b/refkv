"""tools/compare_builds.py and the record it compares (tools/build_record.py): what is reported of two
records, which differences a rule covers, and what a fault, a process that dies and one that is late
give. `just compare-builds` runs them on two builds, which no test does."""

import json
import sys
from pathlib import Path

import compare_builds
import pytest
from compare_builds import Difference, Worker, compared, matches, rules

from refkv.errors import Rejected

pytest.importorskip("pyarrow")  # what reads the chunk map

import build_record  # noqa: E402

WHY = 'why = "the arrays state it"'
RULE = f"""[[expected]]
parts = ["forms"]
member = ["**", "geometry"]
change = ["removed"]
inputs = ["czi/*", "mutants/czi/*"]
{WHY}
"""


def test_the_differences_of_two_records():
    """Each member that differs, at the deepest path both have: one added or removed, one changed, a
    list's tail, values that Python's `==` calls equal, a JSON document held as text (its members'
    order and its spacing too, whether or not another member differs), and a part only one record
    has; a NaN is no difference from itself."""
    was = {"forms": {"a/b": {"geometry": 1, "recipe": [1]}}, "elements": [1, 2, 3],
           "shared": [1, 0.0, float("nan")], "description": '{"a": 1, "b": {"c": 2}}',
           "output.plain": '{"a": 1, "b": 2}', "output.cut": '{"a":1}', "stored": {}}
    now = {"forms": {"a/b": {"recipe": [1, 2]}}, "elements": [1, 5],
           "shared": [True, -0.0, float("nan")], "description": '{"b": {"c": 3}, "a": 1}',
           "output.plain": '{"b": 2, "a": 1}', "output.cut": '{"a": 1}', "chunk_map": []}
    assert compared(json.dumps(was), json.dumps(now)) == [
        Difference("forms", ("a/b", "geometry"), "removed", 1, None),
        Difference("forms", ("a/b", "recipe", "1"), "added", None, 2),
        Difference("elements", ("1",), "changed", 2, 5),
        Difference("elements", ("2",), "removed", 3, None),
        Difference("shared", ("0",), "changed", 1, True),
        Difference("shared", ("1",), "changed", 0.0, -0.0),
        Difference("description", ("b", "c"), "changed", 2, 3),
        Difference("description", (), "reordered", ["a", "b"], ["b", "a"]),
        Difference("output.plain", (), "reordered", ["a", "b"], ["b", "a"]),
        Difference("output.cut", (), "changed", '{"a":1}', '{"a": 1}'),
        Difference("stored", (), "removed", {}, None),
        Difference("chunk_map", (), "added", None, []),
    ]


def test_what_both_builds_fail_alike():
    """A fault both records have is reported, and so is a difference nothing names: neither passes as
    no difference."""
    r = json.dumps({"read": {"profile": "npy"}, "faults": [["output.plain", "AttributeError", "m"]]})
    assert [(d.part, d.was, d.now) for d in compared(r, r)] == [("faults", *[json.loads(r)["faults"]] * 2)]
    assert [d.part for d in compared('{"faults": [["read", "died", "timeout"]]}', '{"read": 1}')] == ["faults"]
    assert [d.part for d in compared('{"read": 1}', '{"read":  1}')] == ["faults"]


def test_what_is_a_fault_and_what_a_refusal():
    """An input's rejection is an answer, and a ValueError of `stored_array`; any other exception is a
    fault, a ValueError elsewhere too."""
    def raising(e: Exception):
        def f():
            raise e

        return f

    faults = build_record.Faults()
    assert faults.attempt("read", raising(Rejected("no"))) == {"error": "Rejected", "message": "no"}
    assert faults.attempt("stored_array", raising(ValueError("grid"))) == {"error": "ValueError", "message": "grid"}
    assert faults.attempt("read", lambda: 1) == 1
    assert faults == []
    assert faults.attempt("output.plain", raising(AttributeError("x"))) is None
    assert faults.attempt("output.plain", raising(ValueError("y"))) is None
    assert faults == [("output.plain", "AttributeError", "x"), ("output.plain", "ValueError", "y")]


def test_what_a_rule_covers(tmp_path):
    """A difference of one of its parts, changes, members and inputs, and no other. A member is one part
    of a path, an element's path with its slashes too, and `**` one or more."""
    (tmp_path / "expected.toml").write_text(RULE)
    (rule,) = rules(tmp_path / "expected.toml")
    d = Difference("forms", ("tiles/3/data", "geometry"), "removed", {}, None)
    assert rule.covers("czi/a.czi", d)
    assert rule.covers("mutants/czi/a.czi", d)
    assert not rule.covers("nd2/a.nd2", d)
    assert not rule.covers("czi/a.czi", Difference("form_text", d.member, d.change, {}, None))
    assert not rule.covers("czi/a.czi", Difference("forms", d.member, "changed", {}, {}))
    assert not rule.covers("czi/a.czi", Difference("forms", ("tiles/3/data", "recipe"), "removed", {}, None))
    assert not rule.covers("czi/a.czi", Difference("forms", ("tiles/3/geometry",), "removed", {}, None))
    assert matches(("**",), ("a", "b"))
    assert not matches(("**",), ())
    assert matches((), ())


@pytest.mark.parametrize("text", [
    RULE.replace(WHY, 'why = " "'), RULE.replace(WHY, ""), RULE + "note = 1\n", RULE.replace("expected", "rule"),
    RULE.replace('["removed"]', '["gone"]'), RULE.replace('["forms"]', '"forms"'),
    RULE.replace('["forms"]', '["faults"]'), RULE.replace('["**", "geometry"]', '"geometry"'),
], ids=["no reason", "a member missing", "another member", "another table", "another change", "parts not a list",
        "a part no rule covers", "member not a list"])
def test_a_rule_not_in_its_form(tmp_path, text):
    (tmp_path / "expected.toml").write_text(text)
    with pytest.raises(ValueError, match="expected"):
        rules(tmp_path / "expected.toml")


def worker(tmp_path, monkeypatch, body: str, *, source: Path | None = None, timeout: float = 30) -> Worker:
    """A worker whose process prints `tmp_path` as refkv's place, then runs `body` for each `line`."""
    script = tmp_path / "record.py"
    first = json.dumps({"refkv": str(tmp_path / "refkv")})
    script.write_text(f"import sys, time\nprint({first!r}, flush=True)\nfor line in sys.stdin:\n    {body}\n")
    monkeypatch.setattr(compare_builds, "RECORD", script)
    return Worker(Path(sys.executable), source or tmp_path, tmp_path, timeout)


def test_a_process_that_dies(tmp_path, monkeypatch):
    """Its input's record says how it ended, and the next input is answered by a new process."""
    w = worker(tmp_path, monkeypatch, "sys.exit(7) if 'bad' in line else print(line, end='', flush=True)")
    died = {"faults": [["read", "died", "its process ended with status 7"]]}
    assert json.loads(w.ask({"input": "bad"})) == died
    assert json.loads(w.ask({"input": "good"})) == {"input": "good"}
    w.close()


def test_a_process_that_is_late(tmp_path, monkeypatch):
    w = worker(tmp_path, monkeypatch, "time.sleep(60)", timeout=0.2)
    assert json.loads(w.ask({"input": "slow"})) == {"faults": [["read", "died", "timeout"]]}


def test_a_worker_of_another_build(tmp_path, monkeypatch):
    """A process that imports refkv from elsewhere would compare a build with itself."""
    with pytest.raises(SystemExit, match="not the build's"):
        worker(tmp_path, monkeypatch, "pass", source=tmp_path / "other").ask({"input": "a"})
