"""The changelogs of the format documents (changelog.py)."""

import posixpath
import re
import subprocess

import changelog
import paths
import pytest

HEAD = "# X\n\nIntro.\n\nConvention version: 0 · UUID: `u` ·\nSchema: [schema.json](x/schema.json)\n\n"
BODY = "This document has two parts.\n\n## 1. One\n\nText.\n\n<!-- profiles:t -->\nold\n<!-- /profiles -->\n"
POINTER = changelog.pointer("x")  # from where tools/paths.py puts x's document to its changes
ADDED = "Added 2026-10-30."


def doc(*paragraphs: str, body: str = BODY) -> str:
    return HEAD + "".join(f"{p}\n\n" for p in paragraphs) + body


def test_changelogs_that_are_well_formed():
    files = {"2026-10-31-a-change.md": "Changed 2026-10-31: a change\nover two lines ([§1](#1-one)).\n",
             "2026-10-31-another.md": "Changed 2026-10-31, with no change to any output: another.\n",
             "2026-10-30-a-third.md":
                 "Changed 2026-10-30, with no change to the output of a file accepted before: x.\n"}
    history = doc(POINTER, f"{changelog.HISTORY} [the log](h.md).")
    for text, changes in ((doc(POINTER, ADDED), files), (doc(POINTER, ADDED), {}),
                          (history, {"2026-10-22-x.md": "Changed 2026-10-22: x.\n"})):
        assert changelog.problems_of("x", text, changes) == []
    assert changelog.check(None) == []


def test_the_pointer_leads_to_the_changes():
    """The pointer is labeled by the format's name and links its change directory from its document."""
    m = re.fullmatch(r"Changes: \[(.*)\]\((.*)\), one file per change\.", POINTER)
    assert m is not None, POINTER
    label, target = m.groups()
    assert label == "changes/x/"
    assert posixpath.normpath(posixpath.join(posixpath.dirname(paths.template("spec", "x")), target)) == (
        paths.template("changes", "x"))


def test_a_document_with_no_version_line():
    assert changelog.problems_of("x", "# no version line\n", {}) == ["x.md: no version line"]


@pytest.mark.parametrize(
    ("file", "text", "problem"),
    [
        ("2026-10-31.md", "Changed 2026-10-31: x.", "not named"),
        ("2026-10-31-x.md", "Changed on 2026-10-31: x.", "not one paragraph"),
        ("2026-10-31-x.md", "Changed 2026-10-31: x.\n\nMore.", "not one paragraph"),
        ("2026-10-31-x.md", "Changed 2026-10-30: x.", "named for 2026-10-31"),
        ("2026-10-31-x.md", "Changed 2026-10-31: x", "does not end in a period"),
        ("2026-10-29-x.md", "Changed 2026-10-29: x.", "dated before the document was added"),
    ],
)
def test_a_malformed_change_file(file, text, problem):
    (found,) = changelog.problems_of("x", doc(POINTER, ADDED), {file: text})
    assert problem in found


@pytest.mark.parametrize(
    ("text", "problem"),
    [
        (doc(POINTER, "Changed 2026-10-31: x.", ADDED), "a change is in the document"),
        (doc(ADDED), "no `Changes: "),
        (doc(POINTER), "does not end in `Added"),
    ],
)
def test_a_malformed_document(text, problem):
    (found,) = changelog.problems_of("x", text, {})
    assert problem in found


def test_a_change_with_no_file_added(tmp_path, monkeypatch):
    """A change outside the changelog, since the base, with no change file the base lacks."""
    changes = tmp_path / paths.template("changes", "x")
    changes.mkdir(parents=True)
    path = tmp_path / paths.template("spec", "x")
    path.parent.mkdir(parents=True, exist_ok=True)
    run = lambda *a: subprocess.run(["git", *a], cwd=tmp_path, check=True, capture_output=True)  # noqa: E731
    run("init", "-q")
    path.write_text(doc(POINTER, ADDED), encoding="utf-8")
    (changes / "2026-10-31-x.md").write_text("Changed 2026-10-31: x.\n", encoding="utf-8")
    run("add", ".")
    run("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "x")
    monkeypatch.setattr(changelog, "ROOT", tmp_path)
    path.write_text(doc(POINTER, ADDED, body=BODY.replace("old", "new")), encoding="utf-8")
    assert changelog.unrecorded(changelog.since("HEAD"), "x", path.read_text(encoding="utf-8")) is None
    # a generated table's markers are no text of the document, and the table between them is
    table = "<!-- generated:t -->\n{}\n<!-- /generated -->\n"
    path.write_text(doc(POINTER, ADDED, body=BODY.replace("Text.\n", table.format("Text."))), encoding="utf-8")
    assert changelog.unrecorded(changelog.since("HEAD"), "x", path.read_text(encoding="utf-8")) is None
    unrecorded = f"x.md: its text changed since HEAD, and no file was added to {paths.template('changes', 'x')}/"
    path.write_text(doc(POINTER, ADDED, body=BODY.replace("Text.\n", table.format("Other."))), encoding="utf-8")
    assert changelog.unrecorded(changelog.since("HEAD"), "x", path.read_text(encoding="utf-8")) == unrecorded
    path.write_text(doc(POINTER, ADDED, body=BODY + "More text.\n"), encoding="utf-8")
    assert changelog.unrecorded(changelog.since("HEAD"), "x", path.read_text(encoding="utf-8")) == unrecorded
    (changes / "2026-11-01-y.md").write_text("Changed 2026-11-01: y.\n", encoding="utf-8")
    assert changelog.unrecorded(changelog.since("HEAD"), "x", path.read_text(encoding="utf-8")) is None


def test_a_document_that_moved(tmp_path, monkeypatch):
    """A document and its change files that moved since the base: compared with themselves there."""
    run = lambda *a: subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a], cwd=tmp_path,  # noqa: E731
                                    check=True, capture_output=True)
    run("init", "-q")
    (tmp_path / "old" / "changes").mkdir(parents=True)
    old_pointer = f"{changelog.POINTER}[changes/x/](changes/), one file per change."  # to old/changes/
    (tmp_path / "old" / "x.md").write_text(doc(old_pointer, ADDED), encoding="utf-8")
    for f in ("2026-10-30-shared.md", "2026-10-30-w.md", "2026-10-31-x.md"):
        (tmp_path / "old" / "changes" / f).write_text(f"Changed 2026-10-30: {f}.\n", encoding="utf-8")
    (tmp_path / "other").mkdir()  # another document's changes, every name x has and the one x's next one has
    for f in ("2026-10-30-shared.md", "2026-10-30-w.md", "2026-10-31-x.md", "2026-11-01-y.md", "2026-11-02-z.md"):
        (tmp_path / "other" / f).write_text(f"Changed 2026-10-30: {f}.\n", encoding="utf-8")
    run("add", ".")
    run("commit", "-qm", "x")
    path, changes = tmp_path / paths.template("spec", "x"), tmp_path / paths.template("changes", "x")
    for there, here in (("old/x.md", path), ("old/changes", changes)):
        here.parent.mkdir(parents=True, exist_ok=True)
        run("mv", there, here.relative_to(tmp_path).as_posix())
    monkeypatch.setattr(changelog, "ROOT", tmp_path)
    assert changelog.unrecorded(changelog.since("HEAD"), "x", path.read_text(encoding="utf-8")) is None
    path.write_text(doc(POINTER, ADDED, body=BODY + "More text.\n"), encoding="utf-8")
    assert changelog.unrecorded(changelog.since("HEAD"), "x", path.read_text(encoding="utf-8")) == (
        f"x.md: its text changed since HEAD, and no file was added to {paths.template('changes', 'x')}/")
    (changes / "2026-11-01-y.md").write_text("Changed 2026-11-01: y.\n", encoding="utf-8")
    assert changelog.unrecorded(changelog.since("HEAD"), "x", path.read_text(encoding="utf-8")) is None


def branch_behind_main(tmp_path, monkeypatch):
    """A repository whose branch `b` left `main` at a commit with document x.md; `main` has since
    changed x.md's text and added its change file. Returns the document's path, with `b` checked out."""
    changes = tmp_path / paths.template("changes", "x")
    changes.mkdir(parents=True)
    path = tmp_path / paths.template("spec", "x")
    path.parent.mkdir(parents=True, exist_ok=True)
    run = lambda *a: subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a], cwd=tmp_path,  # noqa: E731
                                    check=True, capture_output=True)
    run("init", "-q", "-b", "main")
    path.write_text(doc(POINTER, ADDED), encoding="utf-8")
    (changes / "2026-10-31-x.md").write_text("Changed 2026-10-31: x.\n", encoding="utf-8")
    run("add", ".")
    run("commit", "-qm", "x")
    run("branch", "b")
    path.write_text(doc(POINTER, ADDED, body=BODY + "Main's text.\n"), encoding="utf-8")
    (changes / "2026-11-01-main.md").write_text("Changed 2026-11-01: main.\n", encoding="utf-8")
    run("add", ".")
    run("commit", "-qm", "main")
    run("checkout", "-q", "b")
    monkeypatch.setattr(changelog, "ROOT", tmp_path)
    return path


def unrecorded_in(found: list[str]) -> list[str]:
    return [p for p in found if "its text changed since" in p]


def test_a_branch_behind_its_base(tmp_path, monkeypatch):
    """The base's own recorded change to a document is not charged to a branch that lacks it."""
    branch_behind_main(tmp_path, monkeypatch)
    assert unrecorded_in(changelog.check("main")) == []


def test_a_branch_behind_its_base_with_its_own_unrecorded_change(tmp_path, monkeypatch):
    """A branch's own change with no change file fails, though the base added one of its own."""
    path = branch_behind_main(tmp_path, monkeypatch)
    path.write_text(doc(POINTER, ADDED, body=BODY + "The branch's text.\n"), encoding="utf-8")
    assert unrecorded_in(changelog.check("main")) == [
        ("x.md: its text changed since the merge base of main and HEAD, and no file was added to "
         f"{paths.template('changes', 'x')}/")]


SPEC = paths.rel(paths.SPEC)
LINK = "Changes: [changes/h/](changes/h/), one file per change.\n\n"


def spec(tmp_path, monkeypatch, documents: dict[str, str], hubs: dict[str, dict[str, str]]) -> None:
    """A repository of the documents in spec/ (by name, their text) and the hubs' change files (by
    hub, each file's name and text), and no format."""
    (tmp_path / SPEC).mkdir(parents=True)
    for name, text in documents.items():
        (tmp_path / SPEC / f"{name}.md").write_text(text, encoding="utf-8")
    for name, files in hubs.items():
        (tmp_path / paths.rel(paths.CHANGES) / name).mkdir(parents=True, exist_ok=True)
        for file, text in files.items():
            (tmp_path / paths.rel(paths.CHANGES) / name / file).write_text(text, encoding="utf-8")
    monkeypatch.setattr(changelog, "ROOT", tmp_path)


def test_the_documents_in_spec_that_are_well_formed(tmp_path, monkeypatch):
    """A hub's changes are its directory's files, which its document links; a document in spec/ may
    quote a change's form with `<date>`, use the word in prose, and need not be a hub."""
    quoted = ("# Q\n\n```\nChanged <date>: quoted.\n```\n\nA line `Changed <date>, with no change to any\n"
              "output: ...`, wrapped. Changed files are listed; the rule changed 2 of its fields, `changed[0]`\n"
              "is its first, it changed 2.5 times, and the text is unchanged 2026-10-31 on.\n")
    documents = {"h": f"# H\n\n{LINK}Added 2026-10-30.\n", "q": quoted, "plain": "# P\n"}
    files = {"2026-10-31-x.md": "Changed 2026-10-31: x ([§1](../../h.md#1-one)).\n"}
    spec(tmp_path, monkeypatch, documents, {"h": files})
    assert changelog.hubs() == {"h": f"{SPEC}/h.md"}
    assert changelog.changes_dir("h", hub=True) == f"{paths.rel(paths.CHANGES)}/h"
    assert changelog.check(None) == []


@pytest.mark.parametrize(
    "text",
    [
        f"# H\n\n{LINK}Added 2026-10-30.\nChanged 2026-10-31: after the `Added` line.\n",
        f"# H\n\n{LINK}Added 2026-10-30. Changed 2026-10-31: on the `Added` line, rewrapped.\n",
        f"# H\n\n{LINK}Added 2026-10-30. A long line. Changed\n2026-10-31: its date on the next line.\n",
        "# H\n\nIntro.\n\nChanged 2026-10-31, with no change to any output: alone.\n",
        "# H\n\n  Changed 2026-10-31: indented.\n",
        "# H\n\n- Changed 2026-10-31: a list's item.\n",
        "# H\n\n**Changed** 2026-10-31: in bold.\n",
        "# H\n\nChanged on 2026-10-31: a malformed form.\n",
        "# H\n\nChanged: 2026-10-31: a malformed form.\n",
        "# H\n\nChanged 2026-10-1: a malformed date.\n",
        "# H\n\nChanged, 2026-10-31: a malformed form.\n",
        "# H\n\n_Changed_ 2026-10-31: in emphasis.\n",
        "# H\n\nThis sentence was changed\non 2026-10-31, in prose.\n",
        "# H\n\nChanged [2026-10-31](changes/h/2026-10-31-x.md): its date linked.\n",
        "# H\n\nChanged (2026-10-31): in parentheses.\n",
        "# H\n\n**Changed:** 2026-10-31: a bold label.\n",
        "# H\n\nChanged **2026-10-31**: its date in bold.\n",
        "# H\n\nChanged — 2026-10-31: after a dash.\n",
        "# H\n\nChanged since 2026-10-31: after a word.\n",
        "# H\n\nChanged in 2026/10/31: after `in`, its date with slashes.\n",
        "# H\n\nChanged at\n                    2026.10.31: after `at` and a long gap, its date with dots.\n",
        "# H\n\n| Changed                    | 2026‐10‐31 | a table's row, its date with typographic dashes.\n",
        "# H\n\n- example:\n- ```json\n  {}\n  ```\n\nChanged 2026-10-31: after a fence in a list.\n",
        "# H\n\nSome (`a code\nspan`). Changed 2026-10-31: after a span wrapped, `N` rose.\n",
        "# H\n\n```\nChanged 2026-10-31: quoted with a date.\n```\n",
    ],
)
def test_a_document_in_spec_with_a_change_of_its_own(tmp_path, monkeypatch, text):
    spec(tmp_path, monkeypatch, {"h": text}, {})
    assert changelog.check(None) == [
        f"{SPEC}/h.md: a change is in the document: move it to {paths.rel(paths.CHANGES)}/h/<date>-<slug>.md"]


def test_a_hub_document_with_no_link(tmp_path, monkeypatch):
    spec(tmp_path, monkeypatch, {"h": "# H\n\nNo link.\n"}, {"h": {"2026-10-31-x.md": "Changed 2026-10-31: x.\n"}})
    assert changelog.check(None) == [f"{SPEC}/h.md: no link to changes/h/"]


def test_a_malformed_hub_change_file(tmp_path, monkeypatch):
    spec(tmp_path, monkeypatch, {"h": f"# H\n\n{LINK}"}, {"h": {"2026-10-31-x.md": "Changed 2026-10-30: x.\n"}})
    assert changelog.check(None) == [
        f"{paths.rel(paths.CHANGES)}/h/2026-10-31-x.md: dated 2026-10-30, and named for 2026-10-31"]


def test_a_change_directory_of_no_document(tmp_path, monkeypatch):
    """A format's change directory, or a hub's, whose document is missing: a hub's named as a format
    is, too, and the format's own changes are still its directory's."""
    x = tmp_path / paths.template("spec", "x")
    x.parent.mkdir(parents=True)
    x.write_text(doc(POINTER, ADDED), encoding="utf-8")
    (tmp_path / paths.template("changes", "x")).mkdir(parents=True)
    (tmp_path / paths.template("changes", "x") / "2026-10-31-bad.md").write_text("Changed 2026-10-30: x.\n")
    spec(tmp_path, monkeypatch, {}, {"left": {"2026-10-31-a.md": "Changed 2026-10-31: a.\n"},
                                     "x": {"2026-10-31-b.md": "Changed 2026-10-31: b.\n"}})
    (tmp_path / paths.template("changes", "gone")).mkdir(parents=True)
    hubs = paths.rel(paths.CHANGES)
    assert sorted(changelog.check(None)) == sorted([
        f"{paths.template('changes', 'x')}/2026-10-31-bad.md: dated 2026-10-30, and named for 2026-10-31",
        f"{paths.template('changes', 'gone')}/: no document gone",
        f"{hubs}/left/: no document {SPEC}/left.md", f"{hubs}/x/: no document {SPEC}/x.md"])
