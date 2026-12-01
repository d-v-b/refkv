import dataclasses
import subprocess
from pathlib import Path

import history_tags
import pytest

URL = "https://github.com/d-v-b/refkv/blob"
SPEC1 = "# Spec\n\nRevision: 1\n\n## One\n"
VIRTUALIZE9 = "# V\n\nrevision 9\n\n## Nine\n"
SPEC3 = "# Spec\n\nRevision: 3\n\n## Three\n"


def git(root: Path, *args: str) -> str:
    return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", *args],
                          cwd=root, check=True, capture_output=True, text=True).stdout


def commit(root: Path, files: dict[str, str], message: str) -> str:
    for name, text in files.items():
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_text(text, encoding="utf-8")
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", message)
    return git(root, "rev-parse", "HEAD").strip()


def repository(root: Path) -> list[str]:
    """A repository whose live documents went through revisions, and its records of them; its commits."""
    git(root, "init", "-q")
    c1 = commit(root, {"SPEC.md": SPEC1, "VIRTUALIZE.md": VIRTUALIZE9}, "one")
    c2 = commit(root, {"SPEC.md": "# Spec\n\nRevision: 2\n\n## Two\n"}, "two")
    c3 = commit(root, {"SPEC.md": "# Spec\n\nRevision: 2\n\n## Two\n\n## Two more\n"}, "two, edited")
    git(root, "mv", "SPEC.md", "spec-archive.md")
    c4 = commit(root, {"spec-archive.md": SPEC3}, "three, renamed")
    c5 = commit(root, {
        "spec/history/archive/SPEC.r0.md": "# Spec\n\nRevision: 0\n",  # before the repository
        "spec/history/archive/SPEC.r1.md": SPEC1,
        "spec/history/archive/SPEC.r2.md": "# Spec\n\nRevision: 2\n\n## Two more\n",  # no commit's bytes
        "spec/history/archive/SPEC.r3.md": SPEC3,
        "spec/history/archive/REVISIONS.md": "# Revisions\n",
        "spec/history/virtualize/VIRTUALIZE.r9.md": VIRTUALIZE9,
        "design/conformance/virtualize/r1/python.md": "# Notes\n",
        "design/conformance/virtualize/r1/rust.md": "# Notes\n",
        "docs/x.md": ("[one](../spec/history/archive/SPEC.r1.md#one) "
                      "[two](../spec/history/archive/SPEC.r2.md#two-more) "
                      "[log](../spec/history/archive/REVISIONS.md) [dir](../spec/history/)\n"),
        # (written as two parts, so that a rewrite of the repository's own links leaves it)
        "tool.py": (f"# {URL}/main/spec/history/virtualize/VIRTUALIZE.r9.md#nine.\n"
                    f"# {URL}/main/spec/history/archive/SPEC.r3.md.\n# {URL}/main/spec/history/archive/SPEC.r3.md#\n"),
    }, "records")
    c6 = commit(root, {"spec/history/archive/REVISIONS.md": "# Revisions\n\n## 3\n",
                       "design/conformance/virtualize/r1/rust.md": "# Notes\n\nMore.\n"}, "later")
    return [c1, c2, c3, c4, c5, c6]


def test_history_tags(tmp_path: Path):
    c1, _, c3, c4, c5, c6 = repository(tmp_path)
    rows = history_tags.records(tmp_path, "HEAD")
    assert [(r.file, r.tag, r.commit, r.path, r.found_by) for r in rows] == [
        # a round's notes, at the round's last change
        ("design/conformance/virtualize/r1/python.md", "history/zarrify-round-r1", c6,
         "design/conformance/virtualize/r1/python.md", "last change"),
        ("design/conformance/virtualize/r1/rust.md", "history/zarrify-round-r1", c6,
         "design/conformance/virtualize/r1/rust.md", "last change"),
        ("spec/history/archive/REVISIONS.md", "history/vzip-revisions", c6, "spec/history/archive/REVISIONS.md",
         "last change"),
        # a revision before the repository: its record's last change
        ("spec/history/archive/SPEC.r0.md", "history/vzip-spec-r0", c5, "spec/history/archive/SPEC.r0.md",
         "last change"),
        # the live document's exact bytes, under any name
        ("spec/history/archive/SPEC.r1.md", "history/vzip-spec-r1", c1, "SPEC.md", "blob"),
        # the last commit whose revision line reads the revision, of the documents found for SPEC
        ("spec/history/archive/SPEC.r2.md", "history/vzip-spec-r2", c3, "SPEC.md", "revision"),
        ("spec/history/archive/SPEC.r3.md", "history/vzip-spec-r3", c4, "spec-archive.md", "blob"),
        # the area's own document is not named again
        ("spec/history/virtualize/VIRTUALIZE.r9.md", "history/zarrify-r9", c1, "VIRTUALIZE.md", "blob"),
    ]
    assert rows[4].subject == "one"
    text = history_tags.table(rows)
    assert text.splitlines()[0] == "| Tag | Commit | Subject | Record | Path at the tag | Found by |"
    assert f"| `history/vzip-spec-r1` | {c1[:12]} | one | spec/history/archive/SPEC.r1.md | SPEC.md | blob |" in text
    assert history_tags.verify(tmp_path, rows) == []
    # tags, here alone, once
    assert history_tags.apply(tmp_path, rows) == list(dict.fromkeys(r.tag for r in rows))
    assert git(tmp_path, "rev-parse", "history/vzip-spec-r2^{commit}").strip() == c3
    assert history_tags.apply(tmp_path, rows) == []
    # each link to a record, to its tag; a directory's left for a hand
    changed, left = history_tags.rewrite(tmp_path, rows)
    assert changed == ["docs/x.md", "tool.py"]
    assert left == ["docs/x.md: ../spec/history/"]
    assert (tmp_path / "docs/x.md").read_text(encoding="utf-8") == (
        f"[one]({URL}/history/vzip-spec-r1/SPEC.md#one) [two]({URL}/history/vzip-spec-r2/SPEC.md#two-more) "
        f"[log]({URL}/history/vzip-revisions/spec/history/archive/REVISIONS.md) [dir](../spec/history/)\n")
    assert (tmp_path / "tool.py").read_text(encoding="utf-8") == (
        f"# {URL}/history/zarrify-r9/VIRTUALIZE.md#nine.\n"
        f"# {URL}/history/vzip-spec-r3/spec-archive.md.\n# {URL}/history/vzip-spec-r3/spec-archive.md#\n")


def test_verify_missing_heading(tmp_path: Path):
    repository(tmp_path)
    commit(tmp_path, {"docs/y.md": "[x](../spec/history/archive/SPEC.r1.md#two)\n"}, "a link to a heading r1 lacks")
    rows = history_tags.records(tmp_path, "HEAD")
    assert history_tags.verify(tmp_path, rows) == [
        "docs/y.md: #two: no such heading in SPEC.md at history/vzip-spec-r1"]


def test_verify_missing_path(tmp_path: Path):
    repository(tmp_path)
    rows = history_tags.records(tmp_path, "HEAD")
    rows[4] = dataclasses.replace(rows[4], path="nothing.md")
    assert history_tags.verify(tmp_path, rows) == [
        f"spec/history/archive/SPEC.r1.md: no nothing.md at {rows[4].commit[:12]} (history/vzip-spec-r1)"]


def test_verify_tag_at_two_commits(tmp_path: Path):
    repository(tmp_path)
    rows = history_tags.records(tmp_path, "HEAD")
    rows[1] = dataclasses.replace(rows[1], commit=rows[4].commit, path="SPEC.md")
    assert history_tags.verify(tmp_path, rows)[0].startswith("history/zarrify-round-r1: at both ")


def test_apply_tag_elsewhere(tmp_path: Path):
    c1, *_ = repository(tmp_path)
    git(tmp_path, "tag", "history/vzip-revisions", c1)
    with pytest.raises(history_tags.HistoryError, match=f"history/vzip-revisions: exists at {c1[:12]}"):
        history_tags.apply(tmp_path, history_tags.records(tmp_path, "HEAD"))


def test_apply_tag_at_two_commits(tmp_path: Path):
    repository(tmp_path)
    rows = history_tags.records(tmp_path, "HEAD")
    rows[1] = dataclasses.replace(rows[1], commit=rows[4].commit)
    with pytest.raises(history_tags.HistoryError, match="history/zarrify-round-r1: at both"):
        history_tags.apply(tmp_path, rows)


def test_record_of_no_kind():
    with pytest.raises(history_tags.HistoryError, match="neither a revision"):
        history_tags.tag_of("spec/history/archive/notes.md")


def test_record_of_no_area():
    with pytest.raises(history_tags.HistoryError, match="in no directory of records"):
        history_tags.tag_of("spec/history/other/SPEC.r1.md")
