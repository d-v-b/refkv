"""tools/compare_builds.py: what it reports of two records, which differences its rules cover, and what
a process that dies or is late gives. `just compare-builds` runs it on two builds, which no test does."""

import json
import sys
from pathlib import Path

import compare_builds
import pytest
from compare_builds import Difference, Worker, compared, rules

WHY = 'why = "the arrays state it"'
RULE = f"""[[expected]]
parts = ["forms"]
member = "*/geometry"
change = ["removed"]
inputs = "czi/*"
{WHY}
"""


def test_the_differences_of_two_records():
    """Each member that differs, at the deepest path both have: one added or removed, one changed, a
    list's tail, a value of another type that equals it, a JSON document held as text (its members'
    order too), and a part only one record has; a NaN is no difference."""
    was = {"forms": {"0 a": {"geometry": 1, "recipe": [1]}}, "elements": [1, 2, 3], "shared": [1, float("nan")],
           "description": '{"a": 1, "b": {"c": 2}}', "output.plain": '{"a": 1, "b": 2}', "stored": {}}
    now = {"forms": {"0 a": {"recipe": [1, 2]}}, "elements": [1, 5], "shared": [True, float("nan")],
           "description": '{"a": 1, "b": {"c": 3}}', "output.plain": '{"b": 2, "a": 1}', "chunk_map": []}
    assert compared(was, now) == [
        Difference("forms", "0 a/geometry", "removed", 1, None),
        Difference("forms", "0 a/recipe/1", "added", None, 2),
        Difference("elements", "1", "changed", 2, 5),
        Difference("elements", "2", "removed", 3, None),
        Difference("shared", "0", "changed", 1, True),
        Difference("description", "b/c", "changed", 2, 3),
        Difference("output.plain", "", "changed", '{"a": 1, "b": 2}', '{"b": 2, "a": 1}'),
        Difference("stored", "", "removed", {}, None),
        Difference("chunk_map", "", "added", None, []),
    ]


def test_a_record_that_is_not_whole():
    """Two equal records that could not be made whole are a difference all the same."""
    r = {"read": {"profile": "npy"}, "unrecorded": {"error": "AttributeError", "message": "m"}}
    assert [d.part for d in compared(r, r)] == ["unrecorded"]


def test_what_a_rule_covers(tmp_path):
    """A difference of one of its parts, changes, members and inputs, and no other."""
    (tmp_path / "expected.toml").write_text(RULE)
    (rule,) = rules(tmp_path / "expected.toml")
    d = Difference("forms", "3 data/geometry", "removed", {}, None)
    assert rule.covers("czi/a.czi", d)
    assert not rule.covers("nd2/a.nd2", d)
    assert not rule.covers("czi/a.czi", Difference("form_text", d.member, d.change, {}, None))
    assert not rule.covers("czi/a.czi", Difference("forms", d.member, "changed", {}, {}))
    assert not rule.covers("czi/a.czi", Difference("forms", "3 data/recipe", "removed", {}, None))


@pytest.mark.parametrize("text", [
    RULE.replace(WHY, 'why = " "'), RULE.replace(WHY, ""), RULE + "note = 1\n",
    RULE.replace('["removed"]', '["gone"]'), RULE.replace('["forms"]', '"forms"'), RULE.replace("expected", "rule"),
], ids=["no reason", "a member missing", "another member", "another change", "parts not a list", "another table"])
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
    died = {"error": "died", "message": "its process ended with status 7"}
    assert json.loads(w.ask({"input": "bad"}))["read"] == died
    assert json.loads(w.ask({"input": "good"})) == {"input": "good"}
    w.close()


def test_a_process_that_is_late(tmp_path, monkeypatch):
    w = worker(tmp_path, monkeypatch, "time.sleep(60)", timeout=0.2)
    assert json.loads(w.ask({"input": "slow"}))["read"] == {"error": "died", "message": "timeout"}


def test_a_worker_of_another_build(tmp_path, monkeypatch):
    """A process that imports refkv from elsewhere would compare a build with itself."""
    with pytest.raises(SystemExit, match="not the build's"):
        worker(tmp_path, monkeypatch, "pass", source=tmp_path / "other").ask({"input": "a"})
