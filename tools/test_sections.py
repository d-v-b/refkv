"""Tests of tools/sections.py: the anchors, where references are found, and the check
(one test of what it accepts, one per problem it reports)."""

from __future__ import annotations

import argparse
import os
import subprocess
from pathlib import Path

import pytest
import sections

URL = sections.URL

SPEC = """# A spec

## 1. Introduction

### 1.1 Output and equivalence

## 2. The layout

```
## 9. Not a heading
```

## 2. The layout

## 4. Shared
"""

FORMAT = """# TIFF

# Part 1. The convention

## 3. OME-XML

## 4. The image

# Part 2. The profile

## 3. TIFF profile

### 3.1 Reading
"""


@pytest.fixture(autouse=True)
def no_git_environment(monkeypatch):
    """Every git a test runs, the tool's own included, works on the test's repository alone, never
    on one a git hook's environment (GIT_DIR, GIT_INDEX_FILE ...) names."""
    for name in [k for k in os.environ if k.startswith("GIT_")]:
        monkeypatch.delenv(name)


@pytest.fixture
def repo(tmp_path, monkeypatch):
    """A repository of a few documents, as sections.ROOT."""
    files = {
        "spec/refkv.md": SPEC,
        "formats/tiff/spec.md": FORMAT,
    }
    for name, text in files.items():
        (tmp_path / name).parent.mkdir(parents=True, exist_ok=True)
        (tmp_path / name).write_text(text, encoding="utf-8")
    monkeypatch.setattr(sections, "ROOT", tmp_path)
    caches = (sections.headings, sections.anchors, sections.listed_tags, sections.tagged, sections.tagged_anchors)
    for f in caches:
        f.cache_clear()
    yield tmp_path
    for f in caches:
        f.cache_clear()


TAGGED = "https://github.com/d-v-b/refkv/blob/" "history/test-r1"  # a made-up record's tag (`tag`)


def tag(repo: Path) -> None:
    """Make `repo` a git repository whose tag history/test-r1 has an old SPEC.md, and whose
    design/HISTORY.md lists that tag and history/absent-r9, which it lacks."""
    git = ["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false",
           "-c", "tag.gpgsign=false"]
    (repo / "SPEC.md").write_text('# Old\n\n## 3. Keys\n\n<a id="def"></a>\n', encoding="utf-8")
    for args in (["init", "-q"], ["add", "SPEC.md"], ["commit", "-q", "-m", "old"], ["tag", "history/test-r1"]):
        subprocess.run([*git, *args], cwd=repo, check=True, capture_output=True)
    (repo / "SPEC.md").unlink()
    (repo / "design").mkdir()
    rows = "".join(f"| `history/{t}` | 0123456789ab | old | SPEC.md |\n" for t in ("test-r1", "absent-r9"))
    (repo / "design" / "HISTORY.md").write_text(f"| Tag | Commit | Subject | Path |\n|---|---|---|---|\n{rows}")


def test_slug():
    cases = {
        "8.7 Reader policy": "87-reader-policy",
        "3–13. Profiles": "313-profiles",
        "Part 2. The profile": "part-2-the-profile",
        "Appendix A: Complete schema": "appendix-a-complete-schema",
        "1.4 Store inputs (`list`)": "14-store-inputs-list",
        "See [the spec](x.md) now": "see-the-spec-now",
        "snake_case and-hyphen": "snake_case-and-hyphen",
    }
    assert {t: sections.slug(t) for t in cases} == cases


@pytest.mark.usefixtures("repo")
def test_headings():
    hs = sections.headings("spec/refkv.md")
    assert [(h.number, h.anchor) for h in hs] == [
        (None, "a-spec"),
        ("1", "1-introduction"),
        ("1.1", "11-output-and-equivalence"),
        ("2", "2-the-layout"),
        ("2", "2-the-layout-1"),  # a repeat; the fenced one is no heading
        ("4", "4-shared"),
    ]
    parts = [(h.number, h.part) for h in sections.headings("formats/tiff/spec.md") if h.number]
    assert parts == [("3", 1), ("4", 1), ("3", 2), ("3.1", 2)]


def test_regions():
    py = 'x = "§1"  # §2\ndef f():\n    """§3"""\n'
    assert [(r.kind, py[r.start : r.end]) for r in sections.py_regions(py)] == [
        ("string", '"§1"'),
        ("comment", "# §2"),
        ("docstring", '"""§3"""'),
    ]
    ts = 'const a = `x ${b + "§1"} §2`; // §3\nconst r = /"/; /* §4 */\n'
    kinds = [
        (r.kind, ts[r.start : r.end]) for r in sections.c_like_regions(ts, rust=False) if "§" in ts[r.start : r.end]
    ]
    assert kinds == [("string", '"§1"'), ("string", " §2"), ("comment", "// §3"), ("comment", "/* §4 */")]
    rs = "fn f<'a>(c: char) { let s = \"§1\"; let c = '\"'; } /// §2\n"
    assert [rs[r.start : r.end] for r in sections.c_like_regions(rs, rust=True)] == ['"§1"', "/// §2\n"[:-1]]
    md = "§1 `§2`\n```\n§3\n```\n<!-- §4 -->§5\n"
    found = [md[r.start : r.end] for r in sections.md_regions(md)]
    assert "".join(found).count("§") == 2
    assert "§1" in found[0]
    assert "§5" in found[-1]


# ---------------------------------------------------------------- the check


def write(repo, files: dict[str, str]) -> list[str]:
    for name, text in files.items():
        (repo / name).parent.mkdir(parents=True, exist_ok=True)
        (repo / name).write_text(text, encoding="utf-8")
    sections.anchors.cache_clear()
    sections.headings.cache_clear()
    return sections.check_files(sorted(files))


def test_check_accepts(repo):
    """Links to existing headings, other standards' sections, placeholders, bare
    references in the records of past states, and URLs at a tag: of a heading or a
    file the tag has, and of a tag the clone lacks; a link whose text has its heading's number
    among others, or links a heading with no number (`[§2](#x)` too), or names another standard's,
    and a record's "§n" whose heading has moved since."""
    tag(repo)
    problems = write(
        repo,
        {
            "spec/new.md": "[§1.1](refkv.md#11-output-and-equivalence), [§2](#x), RFC 9110 §5.6.7, "
            "cited as §n.\n\n## x\n",
            "python/src/refkv/y.py": f"# spec §1.1 <{URL}spec/refkv.md#11-output-and-equivalence>\n"
            f"# a §2\n# <{URL}spec/refkv.md#2-the-layout-1>\n",
            "js/src/y.ts": f"const s = `(spec §2 <{URL}spec/refkv.md#2-the-layout>)`;\n",
            "conformance/impls/x.md": "bare §3.1 is a record\n",
            "spec/old.md": f"[§3]({TAGGED}/SPEC.md#3-keys), <{TAGGED}/SPEC.md#def>, {TAGGED}/SPEC.md.\n"
            "[§9](https://github.com/d-v-b/refkv/blob/" "history/absent-r9/SPEC.md#nowhere)\n",
            "python/src/refkv/z.py": f"# the old §3\n# <{TAGGED}/SPEC.md#3-keys>\n",
            "spec/labels.md": "[§1 and §1.1](refkv.md#11-output-and-equivalence), [the spec, §2](refkv.md#a-spec), "
            f"[TIFF 6.0 §8 and §9](refkv.md#4-shared), [§2]({URL}spec/refkv.md#2-the-layout)\n",
            "conformance/zarrify/reference/x.py": f"# a record's §7 <{URL}spec/refkv.md#4-shared>\n",
        },
    )
    assert problems == []


def test_check_bare_reference(repo):
    assert write(repo, {"python/src/refkv/y.py": "# see §1.1\n"}) == ["python/src/refkv/y.py:1: bare reference '§1.1'"]


def test_check_bare_reference_after_code_bracket(repo):
    """A bracket in a code span (the interval `[0, size)`) opens no link."""
    assert write(repo, {"spec/new.md": "the bytes `[0, size)` (see §1.2](x.md)\n"}) == [
        "spec/new.md:1: bare reference '§1.2'"
    ]


def test_check_missing_heading(repo):
    assert write(repo, {"spec/new.md": "[§9](refkv.md#9-nothing)\n"}) == [
        "spec/new.md:1: broken link refkv.md#9-nothing (no heading #9-nothing in spec/refkv.md)"
    ]


def test_check_missing_document(repo):
    assert write(repo, {"spec/new.md": "[§1](gone.md#1-introduction)\n"}) == [
        "spec/new.md:1: broken link gone.md#1-introduction (no file spec/gone.md)"
    ]


def test_check_missing_heading_at_tag(repo):
    tag(repo)
    why = "no heading #9-nothing in SPEC.md at the tag history/test-r1"
    assert write(repo, {"spec/new.md": f"[§9]({TAGGED}/SPEC.md#9-nothing)\n"}) == [
        f"spec/new.md:1: broken link {TAGGED}/SPEC.md#9-nothing ({why})"
    ]


def test_check_missing_document_at_tag(repo):
    tag(repo)
    assert write(repo, {"js/src/y.ts": f"// <{TAGGED}/HARNESS.md>\n"}) == [
        f"js/src/y.ts:1: broken link {TAGGED}/HARNESS.md (no file HARNESS.md at the tag history/test-r1)"
    ]


def test_check_unlisted_tag(repo):
    tag(repo)
    url = "https://github.com/d-v-b/refkv/blob/" "history/test-r77/SPEC.md#3-keys"
    assert write(repo, {"js/src/y.ts": f"// §3 <{url}>\n"}) == [
        f"js/src/y.ts:1: broken link {url} (no tag history/test-r77 in design/HISTORY.md)"
    ]


def test_check_missing_heading_by_url(repo):
    assert write(repo, {"js/src/y.ts": f"// §9 <{URL}spec/refkv.md#9-nothing>\n"}) == [
        f"js/src/y.ts:1: broken link {URL}spec/refkv.md#9-nothing (no heading #9-nothing in spec/refkv.md)"
    ]


def test_check_missing_document_by_url(repo):
    assert write(repo, {"js/src/y.ts": f"// §9 <{URL}spec/gone.md#9-nothing>\n"}) == [
        f"js/src/y.ts:1: broken link {URL}spec/gone.md#9-nothing (no file spec/gone.md)"
    ]


def test_check_mislabeled_link(repo):
    """A link whose text's "§n" is not the number of the heading it links."""
    assert write(repo, {"spec/new.md": "[spec §1.2](refkv.md#11-output-and-equivalence)\n"}) == [
        "spec/new.md:1: §1.2 links §1.1"
    ]


def test_check_mislabeled_link_by_url(repo):
    """A Markdown link to a heading's full URL on main whose text's "§n" is not its number."""
    assert write(repo, {"README.md": f"[§9]({URL}spec/refkv.md#4-shared)\n"}) == ["README.md:1: §9 links §4"]


def test_check_mislabeled_url(repo):
    """A "§n" in code followed by the URL of a heading whose number is not n."""
    assert write(repo, {"js/src/y.ts": f"// see §3\n// <{URL}spec/refkv.md#4-shared>\n"}) == [
        "js/src/y.ts:1: §3 links §4"
    ]


def test_check_reads_a_file_that_is_not_added_yet(repo):
    """With no paths given, the check reads what git tracks and what it would: a new file with a
    bare reference fails it before the commit that adds the file, and an ignored one does not."""
    subprocess.run(["git", "init", "-q"], cwd=repo, check=True)
    (repo / ".gitignore").write_text("ignored.py\n", encoding="utf-8")
    subprocess.run(["git", "add", "."], cwd=repo, check=True)
    no_paths = argparse.Namespace(paths=[])
    assert sections.check(no_paths) == 0
    (repo / "ignored.py").write_text("# a bare reference: conventions §3\n", encoding="utf-8")
    assert sections.check(no_paths) == 0
    (repo / "new.py").write_text("# a bare reference: conventions §3\n", encoding="utf-8")
    assert sections.check(no_paths) == 1
