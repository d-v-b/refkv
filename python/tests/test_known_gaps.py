"""conformance/vzip/run.py's `verdict`, which the vzip and phkv conformance runners share: a failure
that no known gap covers fails the run, and so does a known gap that covers no failure."""

import json
import sys

import paths
import pytest

sys.path.insert(0, str(paths.VZIP_CONFORMANCE))
import run as vzip_run


def report(read=None, cross=None, write=None, reject=None) -> dict:
    """A runner's report with the given sections, each `{case: section entry}`."""
    return {"read": read or {}, "cross": cross or {}, "write": write or {}, "reject": reject or {},
            "divergence": []}


def failed(*queries) -> dict:
    """A read or cross entry with a failure for each query (a dict, or None for a crash)."""
    return {"failures": [{"query": q} for q in queries]}


def judge(tmp_path, rep: dict, gaps: dict | None) -> tuple[int, str]:
    known = None
    if gaps is not None:
        known = tmp_path / "known_gaps.json"
        known.write_text(json.dumps(gaps))
    status = vzip_run.verdict(rep, known, tmp_path)
    return status, (tmp_path / "VERDICT.md").read_text()


@pytest.mark.parametrize(("rep", "gaps"), [
    (report(read={"x:basic": failed()}), None),  # nothing fails
    # a whole-case pattern covers a crash, and write and reject failures
    (report(read={"x:basic": failed(None)}, write={"x:d": {"problems": ["p"]}}, reject={"x:c": {"ok": False}}),
     {"read:x:*": "r", "write:x:*": "w", "reject:x:c": "j"}),
    # two overlapping patterns that cover one failure are both in use
    (report(read={"x:basic": failed({"op": "get", "key": "a"})}), {"read:x:*": "r", "read:x:basic": "b"}),
    # a pattern of a key covers a failing query of that key
    (report(cross={"x->y:d": failed({"op": "get", "key": "h/a"})}), {"cross:x->y:*@h/*": "k"}),
])
def test_verdict(tmp_path, rep, gaps):
    status, text = judge(tmp_path, rep, gaps)
    assert status == 0
    assert "UNEXPECTED" not in text
    assert "STALE" not in text


def test_verdict_unexpected_failure(tmp_path):
    status, text = judge(tmp_path, report(read={"x:basic": failed({"op": "get", "key": "a"})}),
                         {"read:x:basic@b": "another key"})
    assert status == 1
    assert "UNEXPECTED read:x:basic (query of 'a')" in text


def test_verdict_key_pattern_does_not_cover_a_crash(tmp_path):
    status, text = judge(tmp_path, report(read={"x:basic": failed(None)}), {"read:x:basic@*": "keyed"})
    assert status == 1
    assert "UNEXPECTED read:x:basic\n" in text


def test_verdict_stale_gap(tmp_path):
    status, text = judge(tmp_path, report(read={"x:basic": failed(None)}),
                         {"read:x:basic": "r", "read:y:*": "closed"})
    assert status == 1
    assert "STALE known gap 'read:y:*'" in text
