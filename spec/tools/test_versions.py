"""A tagged convention's version follows its output (versions.py): one test of the inputs that
change no tagged convention, and one per way an output changes under an unraised version."""

import pytest
import versions

OK = {"profile": "tiff", "entries": 3, "layout": "a", "source": "b", "sources": "c", "order": "d",
      "placement": "e", "summary": "f"}


def rec(name: str, plain: dict | None = None, checksums: object = "plain") -> dict:
    return {"input": name, "plain": dict(OK if plain is None else plain), "checksums": checksums}


def run(versions_: dict[str, int], tags: dict[str, dict], head: dict) -> list[str]:
    return versions.problems(versions_, lambda t: t in tags, lambda t: tags[t], head)


def test_outputs_that_change_no_tagged_convention():
    base = {"tiff/a.tif": rec("tiff/a.tif"), "tiff/gone.tif": rec("tiff/gone.tif")}
    writer = {**OK, "order": "x", "placement": "y", "summary": "z"}  # the writer's, not the output
    head = {"tiff/a.tif": rec("tiff/a.tif", writer), "tiff/new.tif": rec("tiff/new.tif", {**OK, "layout": "q"})}
    changed_at_head = {"tiff/a.tif": rec("tiff/a.tif", {**OK, "layout": "changed"})}
    for versions_, tags, now in [
        ({"tiff": 1}, {"zarrify-tiff-v1": base}, head),  # only the writer's parts, and inputs new or gone
        ({"tiff": 0}, {}, changed_at_head),  # version 0, a draft
        ({"tiff": 2}, {"zarrify-tiff-v1": base}, changed_at_head),  # the version was raised: v2 is new
        ({"tiff": 1, "nd2": 1}, {"zarrify-nd2-v1": base}, changed_at_head),  # tiff v1 not tagged yet
    ]:
        assert run(versions_, tags, now) == []


@pytest.mark.parametrize("now", [
    {**OK, "layout": "changed"},
    {**OK, "source": "changed"},
    {**OK, "sources": "changed"},
    {**OK, "entries": 4},
    {"error": "Rejected", "message": "not a TIFF"},
])
def test_a_tagged_conventions_output_that_changed(now):
    base = {"tiff/a.tif": rec("tiff/a.tif")}
    found = run({"tiff": 1}, {"zarrify-tiff-v1": base}, {"tiff/a.tif": rec("tiff/a.tif", now)})
    assert len(found) == 1
    assert found[0].startswith("tiff: its output changed since zarrify-tiff-v1 (tiff/a.tif)")


def test_a_tagged_conventions_output_with_checksums_that_changed():
    base = {"tiff/a.tif": rec("tiff/a.tif")}
    head = {"tiff/a.tif": rec("tiff/a.tif", checksums={"layout": "with-crcs"})}
    assert len(run({"tiff": 1}, {"zarrify-tiff-v1": base}, head)) == 1


def test_a_tagged_conventions_rejection_whose_message_changed():
    """An input rejected at both revisions counts for its fixture directory's convention."""
    base = {"tiff/bad.tif": rec("tiff/bad.tif", {"error": "Rejected", "message": "one"})}
    head = {"tiff/bad.tif": rec("tiff/bad.tif", {"error": "Rejected", "message": "two"})}
    assert len(run({"tiff": 1}, {"zarrify-tiff-v1": base}, head)) == 1


def test_an_input_another_convention_now_declares():
    """An input whose output now declares another profile counts for both conventions."""
    base = {"tiff/s.tif": rec("tiff/s.tif")}
    head = {"tiff/s.tif": rec("tiff/s.tif", {**OK, "profile": "ndpi"})}
    found = run({"tiff": 1, "ndpi": 1}, {"zarrify-tiff-v1": base, "zarrify-ndpi-v1": base}, head)
    assert [m.split(":")[0] for m in found] == ["ndpi", "tiff"]


def test_the_tags_the_registry_asks_for(capsys, monkeypatch):
    monkeypatch.setattr(versions, "registry", lambda: {"tiff": 0, "nd2": 1, "czi": 3})
    monkeypatch.setattr("sys.argv", ["versions.py", "tags"])
    assert versions.main() == 0
    assert capsys.readouterr().out.split() == ["zarrify-nd2-v1", "zarrify-czi-v3"]
