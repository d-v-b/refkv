"""A tagged convention's version follows its output (versions.py): one test of the inputs that
change no tagged convention, and one per way an output changes under an unraised version."""

import sys
from pathlib import Path

import pytest
import versions

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import paths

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
    rejected = {"tiff/bad.tif": rec("tiff/bad.tif", {"error": "Rejected", "message": "one"})}
    reworded = {"tiff/bad.tif": rec("tiff/bad.tif", {"error": "Rejected", "message": "two"})}
    for versions_, tags, now in [
        ({"tiff": 1}, {"zarrify-tiff-v1": base}, head),  # only the writer's parts, and inputs new or gone
        ({"tiff": 1}, {"zarrify-tiff-v1": {**base, **rejected}}, {**base, **reworded}),  # a rejection reworded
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
    {"error": "Rejected", "message": "not a TIFF"},  # accepted, now rejected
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


def test_a_tagged_conventions_rejection_that_now_fails():
    """A failure is not a rejection (spec/zarrify.md §1.2): the exception's name is compared."""
    base = {"tiff/a.tif": rec("tiff/a.tif"), "tiff/bad.tif": rec("tiff/bad.tif", {"error": "Rejected", "message": "m"})}
    head = {**base, "tiff/bad.tif": rec("tiff/bad.tif", {"error": "IndexError", "message": "m"})}
    assert len(run({"tiff": 1}, {"zarrify-tiff-v1": base}, head)) == 1


def test_a_tag_without_manifests():
    """A tag whose tree holds no manifest (git failed, or the directory moved) fails the check."""
    found = run({"tiff": 1}, {"zarrify-tiff-v1": {}}, {"tiff/a.tif": rec("tiff/a.tif")})
    assert found == [(f"tiff: zarrify-tiff-v1 holds no manifest at {paths.rel(paths.MANIFESTS)}, "
                      "so its outputs cannot be compared")]


def test_a_tagged_convention_no_input_declares():
    base = {"tiff/a.tif": rec("tiff/a.tif")}
    tags = {"zarrify-tiff-v1": base, "zarrify-mrc-dataset-v1": base}
    found = versions.unchecked({"tiff": 1, "mrc-dataset": 1, "nd2": 0}, lambda t: t in tags, lambda t: tags[t])
    assert found == [("mrc-dataset: no input of zarrify-mrc-dataset-v1's manifests declares it, "
                      "so its outputs are not checked")]


def test_an_input_another_convention_now_declares():
    """An input whose output now declares another profile counts for both conventions."""
    base = {"tiff/s.tif": rec("tiff/s.tif")}
    head = {"tiff/s.tif": rec("tiff/s.tif", {**OK, "profile": "ndpi"})}
    found = run({"tiff": 1, "ndpi": 1}, {"zarrify-tiff-v1": base, "zarrify-ndpi-v1": base}, head)
    assert [m.split(":")[0] for m in found] == ["ndpi", "tiff"]


def test_the_tags_the_registry_asks_for():
    """Each version of 1 or more without a tag is tagged at the commit that set it; an existing
    tag is kept, and version 0 has none."""
    made = []
    done = versions.make_tags({"tiff": 0, "nd2": 1, "czi": 3}, lambda t: t == "zarrify-czi-v3",
                              lambda p, v: f"commit-of-{p}-v{v}", lambda t, c: made.append((t, c)))
    assert made == [("zarrify-nd2-v1", "commit-of-nd2-v1")]
    assert done == ["zarrify-czi-v3 exists, kept", "zarrify-nd2-v1 created at commit-of-nd2-v1"]


def test_the_commit_that_set_a_version():
    """The oldest of the newest commits at the version, past later edits of other fields."""
    for history, version, commit in [
        ([("e", 1), ("d", 1), ("c", 0), ("b", 1)], 1, "d"),  # c set 0 back; b's 1 is an older run
        ([("b", 1), ("a", None)], 1, "b"),  # the file was made at b
        ([("c", 2), ("b", 1)], 1, None),  # HEAD is at 2
    ]:
        assert versions.set_in(history, version) == commit

    def lazy():  # read no further than the first commit at another version
        yield ("b", 1)
        yield ("a", 0)
        raise AssertionError("read past the run")
    assert versions.set_in(lazy(), 1) == "b"
